//! Tests internes du backend : assemblage `live` + `boot`, sans E/S (doublures
//! en mémoire des ports). Les tests boîte noire sont dans `core/tests/`
//! (équipe Tests).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use boot::domain::StoreError;
use live::domain::{KernelState, LoaderState};
use shared::Mode;

/// Doublure de `scx_loader`.
struct FakeService {
    state: Mutex<Result<LoaderState, ServiceError>>,
    kernel: Mutex<KernelState>,
    refuse: Mutex<Option<ServiceError>>,
    calls: Mutex<Vec<String>>,
    modes: Vec<Mode>,
}

impl FakeService {
    fn idle() -> Arc<Self> {
        Arc::new(FakeService {
            state: Mutex::new(Ok(LoaderState {
                sched: None,
                mode: None,
            })),
            kernel: Mutex::new(KernelState::Supported { enabled: false }),
            refuse: Mutex::new(None),
            calls: Mutex::new(vec![]),
            modes: Mode::ALL.to_vec(),
        })
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl SchedulerService for FakeService {
    fn kernel(&self) -> KernelState {
        self.kernel.lock().unwrap().clone()
    }
    fn state(&self) -> Result<LoaderState, ServiceError> {
        self.state.lock().unwrap().clone()
    }
    fn modes(&self, _: &str) -> Result<Vec<Mode>, ServiceError> {
        Ok(self.modes.clone())
    }
    fn switch(&self, sched: &str, mode: Mode) -> Result<(), ServiceError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("switch {sched} {}", mode.cli_name()));
        if let Some(e) = self.refuse.lock().unwrap().clone() {
            return Err(e);
        }
        *self.state.lock().unwrap() = Ok(LoaderState {
            sched: Some(sched.into()),
            mode: Some(mode),
        });
        *self.kernel.lock().unwrap() = KernelState::Supported { enabled: true };
        Ok(())
    }
    fn stop(&self) -> Result<(), ServiceError> {
        self.calls.lock().unwrap().push("stop".into());
        if let Some(e) = self.refuse.lock().unwrap().clone() {
            return Err(e);
        }
        *self.state.lock().unwrap() = Ok(LoaderState {
            sched: None,
            mode: None,
        });
        *self.kernel.lock().unwrap() = KernelState::Supported { enabled: false };
        Ok(())
    }
}

fn backend_with(service: Arc<FakeService>, boot: Option<&str>) -> SchedulerBackend {
    let mut backend = SchedulerBackend::with_parts(
        service,
        Arc::new(MemoryBootStore::new(boot.map(str::to_owned))),
    )
    .with_settle(Duration::ZERO);
    let data = backend.load_job()().unwrap();
    backend.on_loaded(data).unwrap();
    backend
}

fn apply(sched: &str, mode: Mode) -> Intent {
    Intent::Apply {
        sched: sched.into(),
        mode,
    }
}

#[test]
fn descriptor_is_valid_and_has_no_files() {
    DESCRIPTOR.check().unwrap();
    assert_eq!(descriptor().id, "scheduler");
    assert!(DESCRIPTOR.managed_files.is_empty());
    assert!(privileged_handler().is_some());
}

#[test]
fn never_has_pending_changes_or_contribution() {
    let service = FakeService::idle();
    let mut backend = backend_with(service, None);
    assert!(!backend.has_pending_changes());
    assert!(backend.pending_summary().is_empty());
    assert!(backend.validate().is_ok());
    assert!(backend.contribution().unwrap().is_empty());
    let job = backend.begin_change(apply("scx_lavd", Mode::Gaming));
    backend.finish_change(job());
    assert!(!backend.has_pending_changes());
    backend.discard();
}

#[test]
fn not_loaded_refuses_to_contribute() {
    let backend =
        SchedulerBackend::with_parts(FakeService::idle(), Arc::new(MemoryBootStore::new(None)));
    assert_eq!(backend.contribution().unwrap_err(), PanelError::NotLoaded);
}

#[test]
fn load_reads_state_and_boot_choice() {
    let boot = BootChoice {
        sched: "scx_cosmos".into(),
        mode: Mode::LowLatency,
    };
    let backend = backend_with(FakeService::idle(), Some(&boot.to_toml()));
    assert_eq!(backend.availability(), Availability::Available);
    assert_eq!(backend.boot().choice(), Some(&boot));
    // Rien ne tourne : le choix part de celui du démarrage.
    assert_eq!(backend.live().model().selection.sched, "scx_cosmos");
    assert!(!backend.live().model().active());
}

#[test]
fn foreign_boot_file_is_kept_apart() {
    let backend = backend_with(FakeService::idle(), Some("default_sched = \"scx_evil\"\n"));
    assert!(backend.boot().choice().is_none());
    assert!(backend.boot().is_foreign());
}

#[test]
fn missing_loader_is_a_visible_explanation() {
    let service = FakeService::idle();
    *service.state.lock().unwrap() = Err(ServiceError::Unavailable("gone".into()));
    let backend = backend_with(service, None);
    assert_eq!(backend.availability(), Availability::Available);
    let issues = backend.health();
    assert_eq!(issues[0].message, "The scx_loader service isn't available");
    assert!(!backend.is_operational());
    assert!(backend.contribution().is_ok());
}

#[test]
fn kernel_without_sched_ext_is_explained() {
    let service = FakeService::idle();
    *service.kernel.lock().unwrap() = KernelState::Unsupported;
    let backend = backend_with(service, None);
    let issues = backend.health();
    assert_eq!(issues[0].message, "Your kernel can't run these schedulers");
}

#[test]
fn starting_a_scheduler_reads_back_the_real_state() {
    let service = FakeService::idle();
    let mut backend = backend_with(service.clone(), None);
    let job = backend.begin_change(apply("scx_bpfland", Mode::PowerSave));
    let feedback = backend.finish_change(job());
    assert_eq!(feedback, Feedback::Done);
    assert_eq!(service.calls(), ["switch scx_bpfland powersave"]);
    let model = backend.live().model();
    assert!(model.active());
    assert_eq!(model.live.sched.as_deref(), Some("scx_bpfland"));
    assert_eq!(model.selection.mode, Mode::PowerSave);
}

#[test]
fn polkit_refusal_is_reported_and_state_unchanged() {
    let service = FakeService::idle();
    *service.refuse.lock().unwrap() = Some(ServiceError::Denied);
    let mut backend = backend_with(service, None);
    let job = backend.begin_change(apply("scx_lavd", Mode::Gaming));
    assert_eq!(backend.finish_change(job()), Feedback::Denied);
    assert!(!backend.live().model().active());
}

#[test]
fn saved_boot_choice_follows_changes() {
    let saved = BootChoice {
        sched: "scx_lavd".into(),
        mode: Mode::Gaming,
    };
    let service = FakeService::idle();
    let mut backend = backend_with(service, Some(&saved.to_toml()));

    let job = backend.begin_change(apply("scx_rusty", Mode::Auto));
    assert_eq!(backend.finish_change(job()), Feedback::Done);
    assert_eq!(
        backend.boot().choice(),
        Some(&BootChoice {
            sched: "scx_rusty".into(),
            mode: Mode::Auto
        })
    );

    let job = backend.begin_change(Intent::Stop);
    assert_eq!(backend.finish_change(job()), Feedback::Done);
    assert!(backend.boot().choice().is_none());
}

#[test]
fn no_saved_choice_stays_unsaved() {
    let mut backend = backend_with(FakeService::idle(), None);
    let job = backend.begin_change(apply("scx_lavd", Mode::Gaming));
    backend.finish_change(job());
    assert!(backend.boot().choice().is_none());
}

#[test]
fn mode_without_settings_falls_back_to_auto() {
    let service = Arc::new(FakeService {
        modes: vec![Mode::Auto, Mode::PowerSave],
        ..Arc::try_unwrap(FakeService::idle()).ok().unwrap()
    });
    let mut backend = backend_with(service.clone(), None);
    let job = backend.begin_change(apply("scx_flash", Mode::Gaming));
    backend.finish_change(job());
    assert_eq!(service.calls(), ["switch scx_flash auto"]);
    assert_eq!(backend.live().model().selection.mode, Mode::Auto);
}

#[test]
fn boot_toggle_saves_the_current_choice_and_clears() {
    let mut backend = backend_with(FakeService::idle(), None);
    let job = backend.begin_change(apply("scx_p2dq", Mode::LowLatency));
    backend.finish_change(job());

    let outcome = backend.boot_job(true)();
    assert_eq!(backend.finish_boot(outcome), Feedback::Done);
    assert_eq!(
        backend.boot().choice(),
        Some(&BootChoice {
            sched: "scx_p2dq".into(),
            mode: Mode::LowLatency
        })
    );

    let outcome = backend.boot_job(false)();
    assert_eq!(backend.finish_boot(outcome), Feedback::Done);
    assert!(backend.boot().choice().is_none());
}

#[test]
fn boot_failure_and_cancel_are_distinguished() {
    let mut backend = backend_with(FakeService::idle(), None);
    for (error, expected) in [
        (StoreError::Cancelled, Feedback::Denied),
        (
            StoreError::Failed("disk full".into()),
            Feedback::BootFailed("disk full".into()),
        ),
    ] {
        let feedback = backend.finish_boot(BootOutcome {
            result: Err(error),
            read: Ok(None),
        });
        assert_eq!(feedback, expected);
    }
}

#[test]
fn unreadable_boot_file_degrades_the_panel() {
    struct Broken;
    impl BootStore for Broken {
        fn read(&self) -> BootRead {
            Err(StoreError::Failed("permission denied".into()))
        }
        fn set(&self, _: &BootChoice) -> Result<(), StoreError> {
            Ok(())
        }
        fn clear(&self) -> Result<(), StoreError> {
            Ok(())
        }
    }
    let mut backend = SchedulerBackend::with_parts(FakeService::idle(), Arc::new(Broken));
    let error = backend.load_job()().unwrap_err();
    backend.on_load_failed(error);
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(matches!(
        backend.contribution(),
        Err(PanelError::Degraded(_))
    ));
}

#[test]
fn poll_follows_changes_made_elsewhere() {
    let service = FakeService::idle();
    let mut backend = backend_with(service.clone(), None);
    assert!(!backend.live().model().active());
    *service.state.lock().unwrap() = Ok(LoaderState {
        sched: Some("scx_flash".into()),
        mode: Some(Mode::PowerSave),
    });
    *service.kernel.lock().unwrap() = KernelState::Supported { enabled: true };
    let poll = backend.poll_job()();
    backend.apply_poll(poll);
    assert!(backend.live().model().active());
    assert_eq!(backend.live().model().selection.sched, "scx_flash");
}

#[test]
fn demo_scenarios_are_chosen_from_the_environment_list() {
    assert_eq!(demo_scenario(None), DemoScenario::Working);
    assert_eq!(
        demo_scenario(Some("fail,scx-missing")),
        DemoScenario::LoaderMissing
    );
    assert_eq!(
        demo_scenario(Some("scx-kernel")),
        DemoScenario::KernelUnsupported
    );
    assert_eq!(
        demo_scenario(Some("scx-denied")),
        DemoScenario::PolkitDenied
    );
}

#[test]
fn demo_backend_works_end_to_end() {
    let mut ports = Ports::unimplemented(glfos_core::SystemPaths::under_root("/nonexistent"));
    ports.mode = RunMode::Demo;
    let mut backend = backend(&ports).with_settle(Duration::ZERO);
    let data = backend.load_job()().unwrap();
    backend.on_loaded(data).unwrap();
    assert!(backend.live().model().active());
    assert!(backend.boot().choice().is_some());
    let job = backend.begin_change(Intent::Stop);
    backend.finish_change(job());
    assert!(!backend.live().model().active());
    assert!(backend.boot().choice().is_none());
}

#[test]
fn unreadable_kernel_state_degrades_the_panel() {
    let service = FakeService::idle();
    *service.kernel.lock().unwrap() = KernelState::Unreadable("permission denied".into());
    let mut backend = SchedulerBackend::with_parts(service, Arc::new(MemoryBootStore::new(None)));
    let error = backend.load_job()().unwrap_err();
    assert!(matches!(error, PanelError::Read { .. }));
    backend.on_load_failed(error);
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
}
