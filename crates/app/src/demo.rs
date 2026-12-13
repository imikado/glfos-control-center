//! Mode démonstration `--demo` (spec §8.2 « Captures d'écran ») : adaptateurs
//! en mémoire, **aucun accès au système**. Les panneaux fournissent leurs
//! propres données factices (`RunMode::Demo`).
//!
//! Scénarios pour la QA et les captures, par la variable `GLFOS_CC_DEMO`
//! (liste séparée par des virgules) :
//!
//! | Valeur | Effet |
//! |---|---|
//! | `update-running` | une mise à jour glf-update tourne pendant 40 s après le lancement (§5.9) |
//! | `update-failed` | idem, et elle se termine en échec |
//! | `update-soon` | une mise à jour automatique est prévue dans 5 min |
//! | `offline` | le test de connexion échoue |
//! | `low-space` | `/nix/store` manque de place |
//! | `no-helper` | pkexec / helper introuvables : application impossible |
//! | `cancel` | l'authentification est annulée (pkexec 126) |
//! | `fail` | la reconstruction échoue (code 1) |
//! | `conflict` | un fichier a changé depuis sa lecture (code 3) |
//! | `warning` | une action après reconstruction échoue (avertissement) |
//! | `wait` | le helper attend une mise à jour (événements `waiting`) |
//! | `slow` | journal de reconstruction long (pour les captures) |
//! | `last-apply-failed` | la dernière application a échoué (affiché au lancement) |

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use glfos_core::contract::{
    ExecutionOptions, ExecutionOutcome, FileInfo, FileSystem, LastRebuild, PortError, Ports,
    PrivilegedExecutor, RunMode, RunningUpdate, UpdateMonitor, UpdateStatus,
};
use glfos_core::entity::{ApplyRequest, HelperExit};
use glfos_core::SystemPaths;
use glfos_panel_api::{
    Event, EventSink, Issue, LogStream, RebuildMode, ResultStatus, Secret, WaitReason,
};

use crate::preflight::{Preflight, SpaceShortage};

/// Scénario de démonstration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scenario(BTreeSet<String>);

impl Scenario {
    /// Analyse `GLFOS_CC_DEMO`.
    pub fn parse(text: &str) -> Self {
        Scenario(
            text.split(',')
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect(),
        )
    }

    /// Depuis l'environnement.
    pub fn from_env() -> Self {
        Scenario::parse(&std::env::var("GLFOS_CC_DEMO").unwrap_or_default())
    }

    /// Vrai si `flag` est demandé.
    pub fn has(&self, flag: &str) -> bool {
        self.0.contains(flag)
    }
}

/// Ports du mode démonstration.
pub fn ports(scenario: &Scenario) -> Ports {
    let paths = SystemPaths::system();
    let mut ports = Ports::unimplemented(paths);
    ports.mode = RunMode::Demo;
    ports.fs = Arc::new(MemoryFs::default());
    ports.executor = Arc::new(DemoExecutor {
        scenario: scenario.clone(),
        fast: false,
    });
    ports.updates = Arc::new(DemoUpdates::new(scenario));
    ports
}

/// Système de fichiers en mémoire, vide au départ ; jamais d'accès disque.
#[derive(Debug, Default)]
pub struct MemoryFs {
    files: Mutex<std::collections::BTreeMap<PathBuf, Vec<u8>>>,
}

impl MemoryFs {
    fn lock(&self) -> std::sync::MutexGuard<'_, std::collections::BTreeMap<PathBuf, Vec<u8>>> {
        self.files.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl FileSystem for MemoryFs {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, PortError> {
        Ok(self.lock().get(path).cloned())
    }
    fn metadata(&self, path: &Path) -> Result<Option<FileInfo>, PortError> {
        Ok(self.lock().get(path).map(|c| FileInfo {
            kind: glfos_core::contract::FileKind::File,
            mode: 0o644,
            uid: 0,
            gid: 0,
            len: c.len() as u64,
        }))
    }
    fn list_dir(&self, _: &Path) -> Result<Vec<String>, PortError> {
        Ok(Vec::new())
    }
    fn write_atomic(&self, path: &Path, contents: &[u8], _: u32) -> Result<(), PortError> {
        self.lock().insert(path.to_path_buf(), contents.to_vec());
        Ok(())
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.lock().remove(path);
        Ok(())
    }
    fn create_dir_all(&self, _: &Path, _: u32) -> Result<(), PortError> {
        Ok(())
    }
}

/// glf-update simulé.
pub struct DemoUpdates {
    start: Instant,
    started_at: SystemTime,
    running_for: Option<Duration>,
    fails: bool,
    soon: bool,
}

impl DemoUpdates {
    fn new(scenario: &Scenario) -> Self {
        let running = scenario.has("update-running") || scenario.has("update-failed");
        DemoUpdates {
            start: Instant::now(),
            started_at: SystemTime::now() - Duration::from_secs(4 * 60),
            running_for: running.then_some(Duration::from_secs(40)),
            fails: scenario.has("update-failed"),
            soon: scenario.has("update-soon"),
        }
    }

    fn running(&self) -> bool {
        self.running_for
            .is_some_and(|limit| self.start.elapsed() < limit)
    }
}

impl UpdateMonitor for DemoUpdates {
    fn lock_held(&self) -> Result<bool, PortError> {
        Ok(self.running())
    }

    fn status(&self) -> Result<UpdateStatus, PortError> {
        let elapsed = self.start.elapsed().as_secs();
        let running = self.running().then(|| RunningUpdate {
            automatic: true,
            since: Some(self.started_at),
            progress: (0..4)
                .map(|i| {
                    format!(
                        "\u{1b}[32mcopying path '/nix/store/{:08}-demo-{}'\u{1b}[0m",
                        elapsed * 4 + i,
                        elapsed * 4 + i
                    )
                })
                .collect(),
        });
        let last_result = match (self.running_for, running.is_some()) {
            (Some(_), false) if self.fails => Some(LastRebuild::Failure(
                "error: build of '/nix/store/…-nixos-system.drv' failed (demo)".into(),
            )),
            (Some(_), false) => Some(LastRebuild::Success),
            _ => None,
        };
        Ok(UpdateStatus {
            running,
            next_automatic: self
                .soon
                .then(|| SystemTime::now() + Duration::from_secs(5 * 60)),
            last_result,
        })
    }
}

/// Vérifications simulées.
pub struct DemoPreflight {
    scenario: Scenario,
}

impl DemoPreflight {
    /// Doublure selon le scénario.
    pub fn new(scenario: &Scenario) -> Self {
        DemoPreflight {
            scenario: scenario.clone(),
        }
    }
}

impl Preflight for DemoPreflight {
    fn disk_space(&self) -> Result<Vec<SpaceShortage>, String> {
        sleep(Duration::from_millis(150));
        Ok(if self.scenario.has("low-space") {
            vec![SpaceShortage {
                path: PathBuf::from("/nix/store"),
                available: 3 * 1024 * 1024 * 1024,
                required: 10 * 1024 * 1024 * 1024,
            }]
        } else {
            Vec::new()
        })
    }

    fn connectivity(&self) -> Result<(), String> {
        sleep(Duration::from_millis(150));
        if self.scenario.has("offline") {
            Err("cache.nixos.org: no route to host (demo)".into())
        } else {
            Ok(())
        }
    }

    fn wiring(&self) -> Vec<Issue> {
        if self.scenario.has("no-helper") {
            vec![Issue::error(
                "The privileged helper of the Control Center is missing: changes cannot be applied.",
            )
            .with_path("/run/current-system/sw/libexec/glfos-control-center-helper")]
        } else {
            Vec::new()
        }
    }
}

/// Helper simulé : émet des événements réalistes, sans rien écrire.
pub struct DemoExecutor {
    scenario: Scenario,
    /// Sans pauses (tests).
    fast: bool,
}

impl PrivilegedExecutor for DemoExecutor {
    fn execute(
        &self,
        request: &ApplyRequest,
        secrets: &[Secret],
        options: ExecutionOptions,
        events: &mut dyn EventSink,
    ) -> Result<ExecutionOutcome, PortError> {
        let s = &self.scenario;
        let fast = self.fast;
        let pause = |ms| {
            if !fast {
                sleep(Duration::from_millis(ms));
            }
        };
        // Fenêtre d'authentification de pkexec.
        pause(1200);
        if s.has("cancel") {
            return Ok(ExecutionOutcome::AuthenticationCancelled);
        }
        let plan = &request.plan;
        events.step("validate", "Checking the plan");
        events.log(&format!(
            "plan: {} panel(s), {} file operation(s), {} action(s), {} secret(s)",
            plan.panels.len(),
            plan.file_op_count(),
            plan.action_count(),
            secrets.len()
        ));
        for op in plan.all_file_ops() {
            events.log(&format!("  {} {}", op.kind(), op.path()));
        }
        if options.dry_run {
            events.warning("dry_run", "dry run: nothing is written", None);
        }
        pause(400);
        if s.has("conflict") {
            let path = plan
                .all_file_ops()
                .next()
                .map(|op| op.path().to_string())
                .unwrap_or_default();
            events.emit(Event::Result {
                status: ResultStatus::Refused,
                reboot_required: false,
                reason: Some("stale_file".into()),
                message: Some(format!("{path} changed since it was read")),
            });
            return Ok(ExecutionOutcome::Exited(HelperExit::Conflict));
        }
        events.step("pre_evaluate", "Evaluating the new configuration");
        pause(600);
        if s.has("wait") {
            events.step("wait_update", "Waiting for glf-update");
            for _ in 0..3 {
                events.emit(Event::Waiting {
                    reason: WaitReason::GlfUpdateRunning,
                    since: Some(crate_time_secs(SystemTime::now()).saturating_sub(180)),
                    detail: Some("glf-update: building the system configuration…".into()),
                });
                pause(1500);
            }
        }
        events.step("write", "Writing files");
        pause(300);
        events.step("stage", "Preparing files");
        pause(300);
        events.step("rebuild", "Rebuilding the system");
        let lines = if s.has("slow") { 200 } else { 25 };
        for i in 0..lines {
            events.emit(Event::Log {
                stream: if i % 7 == 6 {
                    LogStream::Stderr
                } else {
                    LogStream::Stdout
                },
                line: format!(
                    "[{i}/{lines} built]\r\u{1b}[1;34mbuilding\u{1b}[0m '/nix/store/{i:04}abcd-demo-unit-{i}.drv'..."
                ),
            });
            pause(80);
        }
        if s.has("fail") {
            events.emit(Event::Log {
                stream: LogStream::Stderr,
                line: "\u{1b}[31merror:\u{1b}[0m builder for '/nix/store/…-demo.drv' failed with exit code 1".into(),
            });
            events.step("restore", "Restoring files");
            pause(300);
            events.emit(Event::Result {
                status: ResultStatus::Failure,
                reboot_required: false,
                reason: Some("rebuild_failed".into()),
                message: Some("glf-update exited with code 1".into()),
            });
            return Ok(ExecutionOutcome::Exited(HelperExit::Failed));
        }
        if plan.action_count() > 0 {
            events.step("actions", "Running actions");
            pause(300);
            if s.has("warning") {
                events.warning(
                    "action_failed",
                    "demo action failed; it can be retried on its own",
                    plan.panels.first().map(|p| p.panel.as_str()),
                );
            }
        }
        let boot = plan.rebuild == RebuildMode::Boot;
        events.emit(Event::Result {
            status: ResultStatus::Success,
            reboot_required: boot,
            reason: boot.then(|| "boot_mode".into()),
            message: None,
        });
        Ok(ExecutionOutcome::Exited(HelperExit::Success))
    }
}

fn crate_time_secs(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Contenu de `last-apply.json` simulé (`last-apply-failed`).
pub fn last_apply(scenario: &Scenario) -> Option<Vec<u8>> {
    scenario.has("last-apply-failed").then(|| {
        let last = glfos_core::entity::LastApply {
            version: glfos_core::entity::LAST_APPLY_VERSION,
            command: "apply".into(),
            finished: crate_time_secs(SystemTime::now()).saturating_sub(3600),
            status: glfos_panel_api::ResultStatus::Failure,
            reboot_required: false,
            reason: Some("rebuild_failed".into()),
            message: Some("glf-update exited with code 1 (demo)".into()),
            exit_code: 4,
            panels: vec!["demo".into()],
            warnings: vec![],
        };
        serde_json::to_vec(&last).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_core::entity::{ApplyPlan, HelperCommand, PanelPlan};
    use glfos_panel_api::VecEventSink;

    fn request(rebuild: RebuildMode) -> ApplyRequest {
        ApplyRequest::new(
            HelperCommand::Apply,
            ApplyPlan {
                rebuild,
                panels: vec![PanelPlan {
                    panel: "demo".into(),
                    data_version: 1,
                    files: vec![],
                    actions: vec![serde_json::json!({"type": "x"})],
                }],
                ..ApplyPlan::default()
            },
        )
    }

    #[test]
    fn scenario_parsing() {
        let s = Scenario::parse(" fail, Offline ,,");
        assert!(s.has("fail") && s.has("offline") && !s.has("cancel"));
    }

    #[test]
    fn executor_ends_with_a_result_event() {
        for (flags, expected) in [
            ("", ExecutionOutcome::Exited(HelperExit::Success)),
            ("fail", ExecutionOutcome::Exited(HelperExit::Failed)),
            ("conflict", ExecutionOutcome::Exited(HelperExit::Conflict)),
            ("cancel", ExecutionOutcome::AuthenticationCancelled),
        ] {
            let exec = DemoExecutor {
                scenario: Scenario::parse(flags),
                fast: true,
            };
            let mut sink = VecEventSink::default();
            let outcome = exec
                .execute(
                    &request(RebuildMode::Boot),
                    &[],
                    ExecutionOptions::default(),
                    &mut sink,
                )
                .unwrap();
            assert_eq!(outcome, expected, "{flags}");
            if expected != ExecutionOutcome::AuthenticationCancelled {
                assert!(matches!(sink.events.last(), Some(Event::Result { .. })));
            }
        }
    }

    #[test]
    fn memory_fs_round_trip() {
        let fs = MemoryFs::default();
        let p = Path::new("/etc/nixos/x");
        assert_eq!(fs.read(p).unwrap(), None);
        fs.write_atomic(p, b"a", 0o644).unwrap();
        assert_eq!(fs.read(p).unwrap(), Some(b"a".to_vec()));
        fs.remove_file(p).unwrap();
        assert_eq!(fs.metadata(p).unwrap(), None);
    }

    #[test]
    fn update_monitor_scenarios() {
        let quiet = DemoUpdates::new(&Scenario::default());
        let status = quiet.status().unwrap();
        assert!(status.running.is_none() && status.next_automatic.is_none());
        let busy = DemoUpdates::new(&Scenario::parse("update-running,update-soon"));
        let status = busy.status().unwrap();
        assert!(status.running.is_some() && status.next_automatic.is_some());
        assert!(busy.lock_held().unwrap());
    }
}
