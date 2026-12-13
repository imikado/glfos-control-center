//! Backend du panneau Processeur avec une doublure de `scx_loader` (port
//! `SchedulerService`) : service absent, refus polkit, état qui change après un
//! délai, relevés, choix de démarrage qui suit, lecture en échec.
//!
//! Le minuteur de 2 s (visible seulement) vit dans `ui/src/hub.rs` (GTK) : il
//! n'est pas testable ici ; voir le statut TEST-10.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use glfos_panel_api::{Availability, PanelBackend, PanelError};
use glfos_panel_scheduler::boot::domain::{BootRead, BootStore, StoreError};
use glfos_panel_scheduler::change::Feedback;
use glfos_panel_scheduler::live::domain::{
    KernelState, LoaderState, LoaderStatus, SchedulerService, ServiceError,
};
use glfos_panel_scheduler::shared::{BootChoice, Intent, Mode};
use glfos_panel_scheduler::{descriptor, SchedulerBackend};

/// Doublure D-Bus : l'état affiché ne change qu'après `delay` relevés.
struct Loader {
    inner: Mutex<Inner>,
}
struct Inner {
    kernel: KernelState,
    state: Result<LoaderState, ServiceError>,
    pending: Option<(usize, LoaderState)>,
    switch_error: Option<ServiceError>,
    modes: Result<Vec<Mode>, ServiceError>,
    calls: Vec<String>,
}

impl Loader {
    fn new(state: Result<LoaderState, ServiceError>) -> Arc<Self> {
        Arc::new(Loader {
            inner: Mutex::new(Inner {
                kernel: KernelState::Supported { enabled: false },
                state,
                pending: None,
                switch_error: None,
                modes: Ok(Mode::ALL.to_vec()),
                calls: vec![],
            }),
        })
    }
    fn idle() -> Arc<Self> {
        Self::new(Ok(LoaderState {
            sched: None,
            mode: None,
        }))
    }
    fn calls(&self) -> Vec<String> {
        self.inner.lock().unwrap().calls.clone()
    }
    fn with<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        f(&mut self.inner.lock().unwrap())
    }
}

impl SchedulerService for Loader {
    fn kernel(&self) -> KernelState {
        self.inner.lock().unwrap().kernel.clone()
    }
    fn state(&self) -> Result<LoaderState, ServiceError> {
        let mut i = self.inner.lock().unwrap();
        i.calls.push("state".into());
        if let Some((n, next)) = i.pending.take() {
            if n == 0 {
                i.state = Ok(next);
            } else {
                i.pending = Some((n - 1, next));
            }
        }
        i.state.clone()
    }
    fn modes(&self, s: &str) -> Result<Vec<Mode>, ServiceError> {
        let mut i = self.inner.lock().unwrap();
        i.calls.push(format!("modes {s}"));
        i.modes.clone()
    }
    fn switch(&self, s: &str, m: Mode) -> Result<(), ServiceError> {
        let mut i = self.inner.lock().unwrap();
        i.calls.push(format!("switch {s} {}", m.cli_name()));
        if let Some(e) = i.switch_error.clone() {
            return Err(e);
        }
        i.kernel = KernelState::Supported { enabled: true };
        i.state = Ok(LoaderState {
            sched: Some(s.into()),
            mode: Some(m),
        });
        Ok(())
    }
    fn stop(&self) -> Result<(), ServiceError> {
        let mut i = self.inner.lock().unwrap();
        i.calls.push("stop".into());
        if let Some(e) = i.switch_error.clone() {
            return Err(e);
        }
        i.kernel = KernelState::Supported { enabled: false };
        i.state = Ok(LoaderState {
            sched: None,
            mode: None,
        });
        Ok(())
    }
}

/// Fichier de démarrage simulé, avec pannes programmables.
#[derive(Default)]
struct Store {
    content: Mutex<Option<String>>,
    read_error: Mutex<Option<StoreError>>,
    write_error: Mutex<Option<StoreError>>,
    writes: Mutex<u32>,
}
impl Store {
    fn with(content: Option<&str>) -> Arc<Self> {
        let s = Store::default();
        *s.content.lock().unwrap() = content.map(str::to_owned);
        Arc::new(s)
    }
    fn content(&self) -> Option<String> {
        self.content.lock().unwrap().clone()
    }
}
impl BootStore for Store {
    fn read(&self) -> BootRead {
        if let Some(e) = self.read_error.lock().unwrap().clone() {
            return Err(e);
        }
        Ok(self.content())
    }
    fn set(&self, c: &BootChoice) -> Result<(), StoreError> {
        *self.writes.lock().unwrap() += 1;
        if let Some(e) = self.write_error.lock().unwrap().clone() {
            return Err(e);
        }
        *self.content.lock().unwrap() = Some(c.to_toml());
        Ok(())
    }
    fn clear(&self) -> Result<(), StoreError> {
        *self.writes.lock().unwrap() += 1;
        if let Some(e) = self.write_error.lock().unwrap().clone() {
            return Err(e);
        }
        *self.content.lock().unwrap() = None;
        Ok(())
    }
}

fn loaded(loader: &Arc<Loader>, store: &Arc<Store>) -> SchedulerBackend {
    let mut b =
        SchedulerBackend::with_parts(loader.clone(), store.clone()).with_settle(Duration::ZERO);
    let data = b.load_job()().expect("chargement");
    b.on_loaded(data).unwrap();
    b
}

fn apply(s: &str, m: Mode) -> Intent {
    Intent::Apply {
        sched: s.into(),
        mode: m,
    }
}

fn lavd_gaming() -> LoaderState {
    LoaderState {
        sched: Some("scx_lavd".into()),
        mode: Some(Mode::Gaming),
    }
}

#[test]
fn descriptor_has_no_managed_file_and_valid() {
    let d = descriptor();
    d.check().unwrap();
    assert_eq!(d.id, "scheduler");
    assert!(d.managed_files.is_empty());
}

#[test]
fn healthy_loader_has_no_issue_and_never_contributes() {
    let b = loaded(&Loader::idle(), &Store::with(None));
    assert!(b.is_operational());
    assert!(b.health().is_empty());
    assert!(!b.has_pending_changes());
    assert!(b.contribution().unwrap().is_empty());
    assert!(matches!(b.availability(), Availability::Available));
}

#[test]
fn loader_absent_is_a_health_message_not_an_empty_state() {
    let loader = Loader::new(Err(ServiceError::Unavailable("no such name".into())));
    let b = loaded(&loader, &Store::with(None));
    assert_eq!(b.live().model().status, LoaderStatus::Missing);
    assert!(!b.is_operational());
    let health = b.health();
    assert_eq!(health.len(), 1, "{health:?}");
    assert!(matches!(b.availability(), Availability::Available));
}

#[test]
fn kernel_without_sched_ext_is_reported() {
    let loader = Loader::idle();
    loader.with(|i| i.kernel = KernelState::Unsupported);
    let b = loaded(&loader, &Store::with(None));
    assert!(b.live().model().kernel_unsupported());
    assert_eq!(b.health().len(), 1);
    assert!(!b.is_operational());
}

#[test]
fn unreadable_kernel_state_is_degraded_never_empty() {
    let loader = Loader::idle();
    loader.with(|i| i.kernel = KernelState::Unreadable("EIO".into()));
    let mut b = SchedulerBackend::with_parts(loader, Store::with(None));
    let err = b.load_job()().expect_err("lecture en échec");
    b.on_load_failed(err);
    assert!(matches!(b.availability(), Availability::Degraded(_)));
    assert!(matches!(b.contribution(), Err(PanelError::Degraded(_))));
    assert!(!b.health().is_empty());
}

#[test]
fn unreadable_boot_file_is_degraded() {
    let store = Store::with(None);
    *store.read_error.lock().unwrap() = Some(StoreError::Failed("EACCES".into()));
    let mut b = SchedulerBackend::with_parts(Loader::idle(), store);
    let err = b.load_job()().expect_err("lecture en échec");
    b.on_load_failed(err);
    assert!(matches!(b.availability(), Availability::Degraded(_)));
}

#[test]
fn not_loaded_refuses_contribution() {
    let b = SchedulerBackend::with_parts(Loader::idle(), Store::with(None));
    assert!(matches!(b.contribution(), Err(PanelError::NotLoaded)));
}

#[test]
fn live_state_wins_over_boot_choice() {
    let loader = Loader::new(Ok(lavd_gaming()));
    let store = Store::with(Some(
        &BootChoice {
            sched: "scx_rusty".into(),
            mode: Mode::PowerSave,
        }
        .to_toml(),
    ));
    let b = loaded(&loader, &store);
    let sel = &b.live().model().selection;
    assert_eq!((sel.sched.as_str(), sel.mode), ("scx_lavd", Mode::Gaming));
}

#[test]
fn idle_starts_from_boot_choice() {
    let store = Store::with(Some(
        &BootChoice {
            sched: "scx_cosmos".into(),
            mode: Mode::LowLatency,
        }
        .to_toml(),
    ));
    let b = loaded(&Loader::idle(), &store);
    let sel = &b.live().model().selection;
    assert_eq!(
        (sel.sched.as_str(), sel.mode),
        ("scx_cosmos", Mode::LowLatency)
    );
    assert!(!b.boot().is_foreign());
}

#[test]
fn foreign_boot_file_is_flagged_not_dropped() {
    let b = loaded(
        &Loader::idle(),
        &Store::with(Some("default_sched = \"scx_evil\"\n")),
    );
    assert!(b.boot().is_foreign());
    assert!(b.boot().choice().is_none());
}

#[test]
fn state_change_after_delay_is_seen_by_a_later_poll() {
    let loader = Loader::idle();
    let mut b = loaded(&loader, &Store::with(None));
    assert!(!b.live().model().active());
    // Le service ne reflète le nouvel état qu'au 3e relevé.
    loader.with(|i| i.pending = Some((2, lavd_gaming())));
    for _ in 0..2 {
        let poll = b.poll_job()();
        b.apply_poll(poll);
        assert!(b.live().model().live.sched.is_none());
    }
    let poll = b.poll_job()();
    b.apply_poll(poll);
    assert_eq!(b.live().model().live.sched.as_deref(), Some("scx_lavd"));
    assert!(b.live().model().active());
}

#[test]
fn polling_does_not_write_anything() {
    let loader = Loader::idle();
    let store = Store::with(None);
    let mut b = loaded(&loader, &store);
    for _ in 0..5 {
        let p = b.poll_job()();
        b.apply_poll(p);
    }
    assert_eq!(*store.writes.lock().unwrap(), 0);
    assert!(loader
        .calls()
        .iter()
        .all(|c| c == "state" || c.starts_with("modes")));
}

#[test]
fn modes_are_fetched_once_per_scheduler() {
    let loader = Loader::idle();
    let mut b = loaded(&loader, &Store::with(None));
    let before = loader
        .calls()
        .iter()
        .filter(|c| c.starts_with("modes"))
        .count();
    for _ in 0..3 {
        let p = b.poll_job()();
        b.apply_poll(p);
    }
    let after = loader
        .calls()
        .iter()
        .filter(|c| c.starts_with("modes"))
        .count();
    assert!(
        after - before <= 1,
        "modes relus à chaque relevé : {after} contre {before}"
    );
    b.select_scheduler("scx_evil");
    assert_eq!(
        b.live().model().selection.sched,
        "scx_lavd",
        "ordonnanceur hors liste refusé"
    );
    b.select_scheduler("scx_rusty");
    assert_eq!(b.live().model().selection.sched, "scx_rusty");
}

#[test]
fn switch_success_updates_state() {
    let loader = Loader::idle();
    let mut b = loaded(&loader, &Store::with(None));
    let out = b.begin_change(apply("scx_lavd", Mode::Gaming))();
    assert_eq!(b.finish_change(out), Feedback::Done);
    assert!(loader
        .calls()
        .contains(&"switch scx_lavd gaming".to_string()));
    assert!(b.live().model().active());
}

#[test]
fn polkit_refusal_is_denied_and_changes_nothing() {
    let loader = Loader::idle();
    loader.with(|i| i.switch_error = Some(ServiceError::Denied));
    let store = Store::with(Some(
        &BootChoice {
            sched: "scx_lavd".into(),
            mode: Mode::Auto,
        }
        .to_toml(),
    ));
    let mut b = loaded(&loader, &store);
    let out = b.begin_change(apply("scx_rusty", Mode::Gaming))();
    assert_eq!(b.finish_change(out), Feedback::Denied);
    assert_eq!(
        *store.writes.lock().unwrap(),
        0,
        "le choix de démarrage ne bouge pas après un refus"
    );
    assert!(!b.live().model().active());
}

#[test]
fn service_failure_is_reported_with_message() {
    let loader = Loader::idle();
    loader.with(|i| i.switch_error = Some(ServiceError::Failed("boom".into())));
    let mut b = loaded(&loader, &Store::with(None));
    let out = b.begin_change(apply("scx_lavd", Mode::Gaming))();
    assert_eq!(b.finish_change(out), Feedback::Failed("boom".into()));
}

#[test]
fn service_vanishing_during_change_is_failed() {
    let loader = Loader::idle();
    loader.with(|i| i.switch_error = Some(ServiceError::Unavailable("gone".into())));
    let mut b = loaded(&loader, &Store::with(None));
    let out = b.begin_change(apply("scx_lavd", Mode::Gaming))();
    assert!(matches!(b.finish_change(out), Feedback::Failed(_)));
}

#[test]
fn unsupported_mode_falls_back_to_auto() {
    let loader = Loader::idle();
    loader.with(|i| i.modes = Ok(vec![Mode::Auto, Mode::Gaming]));
    let mut b = loaded(&loader, &Store::with(None));
    let out = b.begin_change(apply("scx_lavd", Mode::PowerSave))();
    assert_eq!(b.finish_change(out), Feedback::Done);
    assert!(
        loader.calls().contains(&"switch scx_lavd auto".to_string()),
        "{:?}",
        loader.calls()
    );
}

#[test]
fn saved_boot_choice_follows_changes_and_clears_on_stop() {
    let loader = Loader::idle();
    let store = Store::with(Some(
        &BootChoice {
            sched: "scx_lavd".into(),
            mode: Mode::Gaming,
        }
        .to_toml(),
    ));
    let mut b = loaded(&loader, &store);
    let out = b.begin_change(apply("scx_rusty", Mode::Auto))();
    assert_eq!(b.finish_change(out), Feedback::Done);
    let saved = BootChoice::parse(&store.content().unwrap()).unwrap();
    assert_eq!(
        (saved.sched.as_str(), saved.mode),
        ("scx_rusty", Mode::Auto)
    );
    let out = b.begin_change(Intent::Stop)();
    assert_eq!(b.finish_change(out), Feedback::Done);
    assert_eq!(store.content(), None);
}

#[test]
fn without_saved_choice_changes_never_write_the_boot_file() {
    let loader = Loader::idle();
    let store = Store::with(None);
    let mut b = loaded(&loader, &store);
    let out = b.begin_change(apply("scx_lavd", Mode::Gaming))();
    b.finish_change(out);
    let out = b.begin_change(Intent::Stop)();
    b.finish_change(out);
    assert_eq!(*store.writes.lock().unwrap(), 0);
}

#[test]
fn boot_write_failure_after_successful_switch_is_reported() {
    let loader = Loader::idle();
    let store = Store::with(Some(
        &BootChoice {
            sched: "scx_lavd".into(),
            mode: Mode::Gaming,
        }
        .to_toml(),
    ));
    *store.write_error.lock().unwrap() = Some(StoreError::Failed("disk full".into()));
    let mut b = loaded(&loader, &store);
    let out = b.begin_change(apply("scx_rusty", Mode::Auto))();
    assert_eq!(
        b.finish_change(out),
        Feedback::BootFailed("disk full".into())
    );
}

#[test]
fn boot_authentication_cancelled_is_denied() {
    let store = Store::with(None);
    *store.write_error.lock().unwrap() = Some(StoreError::Cancelled);
    let mut b = loaded(&Loader::idle(), &store);
    let out = b.boot_job(true)();
    assert_eq!(b.finish_boot(out), Feedback::Denied);
    assert!(b.boot().choice().is_none());
}

#[test]
fn boot_set_and_clear_jobs_use_current_selection() {
    let store = Store::with(None);
    let loader = Loader::new(Ok(lavd_gaming()));
    let mut b = loaded(&loader, &store);
    let out = b.boot_job(true)();
    assert_eq!(b.finish_boot(out), Feedback::Done);
    assert_eq!(
        store.content().unwrap(),
        BootChoice {
            sched: "scx_lavd".into(),
            mode: Mode::Gaming
        }
        .to_toml()
    );
    assert!(b.boot().choice().is_some());
    let out = b.boot_job(false)();
    assert_eq!(b.finish_boot(out), Feedback::Done);
    assert_eq!(store.content(), None);
    assert!(b.boot().choice().is_none());
}

#[test]
fn boot_failure_is_a_boot_failed_feedback() {
    let store = Store::with(None);
    *store.write_error.lock().unwrap() = Some(StoreError::Failed("nope".into()));
    let mut b = loaded(&Loader::idle(), &store);
    let out = b.boot_job(true)();
    assert_eq!(b.finish_boot(out), Feedback::BootFailed("nope".into()));
}
