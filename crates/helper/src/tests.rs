//! Tests internes de la séquence complète, en bac à sable : vrai système de
//! fichiers (dossier temporaire), vrais processus (faux glf-update et faux
//! nixos-rebuild en shell), panneau `demo` piloté par les cas d'usage de
//! `glfos-core`. Nix et l'édition Nix sont simulés.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use glfos_core::contract::{NixEvaluator, PortError, Ports, UpdateMonitor, UpdateStatus};
use glfos_core::entity::{encode_helper_input, ApplyRequest, HelperCommand, HelperExit};
use glfos_core::usecase;
use glfos_core::SystemPaths;
use glfos_panel_api::secrecy::SecretString;
use glfos_panel_api::{Event, PanelBackend, ResultStatus, Secret, VecEventSink, WaitReason};
use glfos_registry::cores::glfos_panel_demo as demo;

use crate::context::{Context, PreEvaluation, Settings};
use crate::host::SysHost;
use crate::run::{execute, Cli, Command, RecoverMode};
use glfos_nix::editor::GlfosNixEditor;
use glfos_system::fs::LocalFileSystem;

// ---------------------------------------------------------------- doublures

/// `parse_check` refuse `syntax error` ; la pré-évaluation échoue si le
/// drapeau est levé.
#[derive(Default)]
struct FakeNix {
    fail_eval: bool,
}

impl NixEvaluator for FakeNix {
    fn parse_check(&self, source: &str) -> Result<(), PortError> {
        if source.contains("syntax error") {
            Err(PortError::Parse {
                what: "nix".into(),
                message: "unexpected token".into(),
            })
        } else {
            Ok(())
        }
    }
    fn eval_json(&self, _: &str) -> Result<serde_json::Value, PortError> {
        Err(PortError::NotImplemented("eval_json"))
    }
    fn toplevel_drv_path(&self, dir: &Path, configuration: &str) -> Result<String, PortError> {
        assert_eq!(configuration, "GLF-OS");
        assert!(dir.join("flake.nix").exists());
        if self.fail_eval {
            Err(PortError::Parse {
                what: "nix eval".into(),
                message: "error: The option `foo' does not exist.".into(),
            })
        } else {
            Ok("/nix/store/aaaa-nixos-system.drv".into())
        }
    }
}

/// Verrou de glf-update : une valeur par appel, puis `false`.
#[derive(Default)]
struct FakeUpdates {
    held: Mutex<Vec<bool>>,
    always: bool,
}

impl UpdateMonitor for FakeUpdates {
    fn lock_held(&self) -> Result<bool, PortError> {
        let mut held = self
            .held
            .lock()
            .map_err(|_| PortError::Other("poisoned".into()))?;
        Ok(self.always || (!held.is_empty() && held.remove(0)))
    }
    fn status(&self) -> Result<UpdateStatus, PortError> {
        Ok(UpdateStatus::default())
    }
}

// ---------------------------------------------------------------- bac à sable

const DEFAULT_NIX: &str =
    "{ lib, pkgs, ... }:\n{\n  imports = [ ./demo.nix ];\n  environment.systemPackages = [ ];\n  # Add your custom configuration here ↓\n}\n";
const LEGACY: &str =
    "{ ... }:\n{\n  environment.etc.\"glfos-demo.txt\".text = \"From the legacy app\";\n}\n";
const FLAKE: &str =
    "# GLF-FLAKE-SCHEMA: 2\n{ outputs = { ... }: { nixosConfigurations.\"GLF-OS\" = { }; }; }\n";

/// Faux glf-update : `--capabilities`, journal des appels et du dossier
/// préparé, code de sortie lu dans `codes` (un par appel, `0` ensuite).
const FAKE_GLF_UPDATE: &str = r#"#!/bin/sh
dir=$(dirname "$0")
if [ "$1" = "--capabilities" ]; then echo "apply-config=1"; exit 0; fi
echo "$@" >> "$dir/calls.log"
ls -A "$3" | tr '\n' ' ' >> "$dir/staged.log"; echo >> "$dir/staged.log"
code=0
if [ -s "$dir/codes" ]; then code=$(head -n1 "$dir/codes"); sed -i 1d "$dir/codes"; fi
echo "building the system configuration..."
echo "warning: fake" >&2
exit "$code"
"#;

const FAKE_NIXOS_REBUILD: &str = r#"#!/bin/sh
dir=$(dirname "$0")
echo "$@" >> "$dir/rebuild.log"
code=0
if [ -s "$dir/codes" ]; then code=$(head -n1 "$dir/codes"); sed -i 1d "$dir/codes"; fi
exit "$code"
"#;

struct Sandbox {
    _tmp: tempfile::TempDir,
    paths: SystemPaths,
    bin: PathBuf,
}

fn write_exec(path: &Path, content: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, content).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::symlink_metadata(path)
        .unwrap()
        .permissions()
        .mode()
        & 0o7777
}

impl Sandbox {
    fn new(legacy: bool) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let mut paths = SystemPaths::under_root(tmp.path());
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec(&bin.join("glf-update"), FAKE_GLF_UPDATE);
        write_exec(&bin.join("nixos-rebuild"), FAKE_NIXOS_REBUILD);
        paths.glf_update = bin.join("glf-update");
        let etc = &paths.etc_nixos;
        std::fs::create_dir_all(etc.join("customConfig")).unwrap();
        std::fs::write(etc.join("flake.nix"), FLAKE).unwrap();
        std::fs::write(
            etc.join("configuration.nix"),
            "{ imports = [ ./customConfig ]; }\n",
        )
        .unwrap();
        std::fs::write(etc.join("customized.nix"), "{ }\n").unwrap();
        std::fs::write(etc.join("glf-customizer-state.nix"), "{ }\n").unwrap();
        std::fs::write(etc.join("customConfig/default.nix"), DEFAULT_NIX).unwrap();
        if legacy {
            std::fs::write(etc.join("customConfig/demo.nix"), LEGACY).unwrap();
        }
        // GLF OS livre customConfig/ en lecture seule (§4.6).
        crate::host::Host::set_mode(&host(), &etc.join("customConfig"), 0o555).unwrap();
        Sandbox {
            _tmp: tmp,
            paths,
            bin,
        }
    }

    fn etc(&self, rel: &str) -> PathBuf {
        self.paths.etc_nixos.join(rel)
    }

    fn read(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.etc(rel)).ok()
    }

    fn codes(&self, codes: &[i32]) {
        let text: String = codes.iter().map(|c| format!("{c}\n")).collect();
        std::fs::write(self.bin.join("codes"), text).unwrap();
    }

    fn log(&self, name: &str) -> String {
        std::fs::read_to_string(self.bin.join(name)).unwrap_or_default()
    }

    fn ports(&self) -> Ports {
        let mut ports = Ports::unimplemented(self.paths.clone());
        ports.fs = Arc::new(LocalFileSystem::strict());
        ports.nix = Arc::new(FakeNix::default());
        ports.updates = Arc::new(FakeUpdates::default());
        ports
    }

    fn ctx(&self) -> Context {
        let settings = Settings {
            poll_interval: std::time::Duration::from_millis(1),
            nixos_rebuild: self.bin.join("nixos-rebuild"),
            ..Settings::default()
        };
        Context {
            ports: self.ports(),
            editor: Box::new(GlfosNixEditor),
            host: Box::new(host()),
            descriptors: glfos_registry::descriptors(),
            handlers: glfos_registry::handlers(),
            settings,
        }
    }

    /// Panneau `demo` chargé depuis le bac à sable.
    fn demo(&self) -> demo::DemoBackend {
        let mut backend = demo::backend(&self.ports());
        let loaded = (backend.load_job())().unwrap();
        backend.on_loaded(loaded).unwrap();
        backend
    }

    /// Plan assemblé par les cas d'usage de l'interface (§5.1, étapes 1 à 3).
    fn plan_for(&self, backend: &demo::DemoBackend) -> (ApplyRequest, Vec<Secret>) {
        let ports = self.ports();
        let descriptors = glfos_registry::descriptors();
        let wiring = usecase::read_wiring(ports.fs.as_ref(), &self.paths, &descriptors).unwrap();
        let submissions =
            usecase::collect([backend as &dyn PanelBackend], &Default::default()).unwrap();
        let plan = usecase::assemble(submissions, &descriptors, &wiring, &GlfosNixEditor).unwrap();
        usecase::validate_plan(
            &plan.plan,
            &usecase::Whitelist::new(&descriptors),
            ports.nix.as_ref(),
        )
        .unwrap();
        (plan.request(), plan.secrets)
    }
}

fn host() -> SysHost {
    SysHost {
        journal_socket: PathBuf::from("/nonexistent/journal/socket"),
    }
}

fn cli(command: HelperCommand, dry_run: bool) -> Cli {
    Cli {
        command: Command::Request(command),
        dry_run,
    }
}

fn run(
    ctx: &Context,
    request: &ApplyRequest,
    secrets: &[Secret],
    dry_run: bool,
) -> (HelperExit, Vec<Event>) {
    let input = encode_helper_input(request, secrets).unwrap();
    let mut sink = VecEventSink::default();
    let exit = execute(ctx, cli(request.command, dry_run), &input, &mut sink);
    (exit, sink.events)
}

fn result(events: &[Event]) -> (ResultStatus, Option<String>) {
    match events.last() {
        Some(Event::Result { status, reason, .. }) => (*status, reason.clone()),
        other => panic!("last event is not a result: {other:?}"),
    }
}

/// Panneau `demo` modifié : message, marqueur après reconstruction, PIN.
fn changed_demo(sb: &Sandbox) -> demo::DemoBackend {
    let mut backend = sb.demo();
    backend.set_message("Hello from the Control Center");
    backend.set_marker(Some("applied".into()));
    backend.set_pin(Some(SecretString::from("hunter2".to_owned())));
    backend
}

fn assert_untouched(sb: &Sandbox) {
    assert_eq!(
        sb.read("customConfig/default.nix").as_deref(),
        Some(DEFAULT_NIX)
    );
    assert_eq!(sb.read("customConfig/demo.nix").as_deref(), Some(LEGACY));
    assert!(!sb.etc("customConfig/GLF-Apps").exists());
    assert!(!sb.paths.journal().exists());
    assert_eq!(mode(&sb.etc("customConfig")), 0o555);
}

// ---------------------------------------------------------------- tests

#[test]
fn complete_application_with_glf_update() {
    let sb = Sandbox::new(true);
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert_eq!(result(&events).0, ResultStatus::Success);

    // Fichiers du helper.
    let nix = sb.read("customConfig/GLF-Apps/demo/demo.nix").unwrap();
    assert!(nix.contains("Hello from the Control Center"));
    assert!(sb
        .read("customConfig/GLF-Apps/demo/settings.json")
        .is_some());
    let index = sb.read("customConfig/GLF-Apps/default.nix").unwrap();
    assert!(index.contains("./demo/demo.nix"));
    let default = sb.read("customConfig/default.nix").unwrap();
    assert!(default.contains("./GLF-Apps") && !default.contains("./demo.nix"));
    assert!(
        sb.read("customConfig/demo.nix").is_none(),
        "legacy file migrated"
    );
    // Droits de la zone réservée (§4.6).
    assert_eq!(mode(&sb.etc("customConfig/GLF-Apps/demo/demo.nix")), 0o444);
    assert_eq!(mode(&sb.etc("customConfig/GLF-Apps/demo")), 0o555);
    assert_eq!(mode(&sb.etc("customConfig/GLF-Apps")), 0o555);
    assert_eq!(mode(&sb.etc("customConfig")), 0o555);
    // Transaction validée, sauvegarde gardée.
    assert!(!sb.paths.journal().exists());
    assert_eq!(
        std::fs::read_dir(sb.paths.backups_dir()).unwrap().count(),
        1
    );
    // glf-update appelé avec --switch et un dossier préparé conforme.
    let calls = sb.log("calls.log");
    assert!(calls.starts_with("--apply-config --staged "), "{calls}");
    assert!(calls.trim_end().ends_with("--switch"));
    assert!(calls.contains("/run/glf-customizer/apply-"));
    assert_eq!(
        sb.log("staged.log").trim(),
        "customized.nix glf-customizer-state.nix"
    );
    assert_eq!(
        std::fs::read_dir(&sb.paths.staging_root).unwrap().count(),
        0
    );
    // Actions après reconstruction.
    let marker = sb.paths.resolve(Path::new(demo::privileged::MARKER_FILE));
    assert_eq!(std::fs::read_to_string(marker).unwrap(), "applied\n");
    // Sortie de glf-update relayée.
    assert!(events.iter().any(
        |e| matches!(e, Event::Log { line, .. } if line == "building the system configuration...")
    ));
    // Aucun secret nulle part.
    let last = std::fs::read_to_string(sb.paths.last_apply()).unwrap();
    assert!(last.contains("\"status\": \"success\""));
    let everything = format!("{events:?}{last}{}", sb.log("calls.log"));
    assert!(!everything.contains("hunter2"));

    // Rechargé, le panneau n'a plus rien en attente ; un second plan est vide.
    let reloaded = sb.demo();
    assert!(
        !reloaded.has_pending_changes(),
        "{:?}",
        reloaded.pending_summary()
    );
}

fn failing_code(code: i32, exit: HelperExit, reason: &str) {
    let sb = Sandbox::new(true);
    sb.codes(&[code]);
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    let (got, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(got, exit, "{events:#?}");
    assert_eq!(
        result(&events),
        (ResultStatus::Failure, Some(reason.into()))
    );
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::Step { id, .. } if id == "restore")));
    assert_untouched(&sb);
    // Pas d'action après une reconstruction en échec.
    assert!(!sb
        .paths
        .resolve(Path::new(demo::privileged::MARKER_FILE))
        .exists());
}

#[test]
fn failed_after_rebuild_action_is_a_warning() {
    let sb = Sandbox::new(true);
    // Le marqueur ne peut pas être écrit : un dossier occupe son chemin.
    let marker = sb.paths.resolve(Path::new(demo::privileged::MARKER_FILE));
    std::fs::create_dir_all(&marker).unwrap();
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    // La configuration est appliquée et gardée (§5.8) ; l'échec est signalé.
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert_eq!(result(&events).0, ResultStatus::Success);
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Warning { code, panel, .. }
            if code == "action_failed" && panel.as_deref() == Some("demo")
    )));
    assert!(sb.read("customConfig/GLF-Apps/demo/demo.nix").is_some());
    assert!(!sb.paths.journal().exists());
    let last = std::fs::read_to_string(sb.paths.last_apply()).unwrap();
    assert!(last.contains("action_failed"));
}

#[test]
fn glf_update_failure_restores_our_files() {
    failing_code(1, HelperExit::Failed, "rebuild_failed");
}

#[test]
fn staging_refused_restores_our_files() {
    failing_code(2, HelperExit::Failed, "staging_refused");
}

#[test]
fn interrupted_installation_asks_to_retry() {
    failing_code(76, HelperExit::RetryNeeded, "retry_needed");
}

#[test]
fn busy_glf_update_keeps_files_waits_and_retries() {
    let sb = Sandbox::new(true);
    sb.codes(&[75, 75, 0]);
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    let retries = events
        .iter()
        .filter(|e| {
            matches!(
                e,
                Event::Waiting {
                    reason: WaitReason::GlfUpdateRetry,
                    ..
                }
            )
        })
        .count();
    assert_eq!(retries, 2);
    assert_eq!(sb.log("calls.log").lines().count(), 3);
    assert!(sb.read("customConfig/GLF-Apps/demo/demo.nix").is_some());
}

#[test]
fn running_update_is_awaited_before_writing() {
    let sb = Sandbox::new(false);
    let mut ctx = sb.ctx();
    ctx.ports.updates = Arc::new(FakeUpdates {
        held: Mutex::new(vec![true, true, false]),
        always: false,
    });
    let mut backend = sb.demo();
    backend.set_message("Hi");
    let (request, secrets) = sb.plan_for(&backend);
    let (exit, events) = run(&ctx, &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success);
    let waiting = events
        .iter()
        .position(|e| {
            matches!(
                e,
                Event::Waiting {
                    reason: WaitReason::GlfUpdateRunning,
                    ..
                }
            )
        })
        .unwrap();
    let write = events
        .iter()
        .position(|e| matches!(e, Event::Step { id, .. } if id == "write"))
        .unwrap();
    assert!(waiting < write);
}

#[test]
fn wait_timeout_writes_nothing() {
    let sb = Sandbox::new(true);
    let mut ctx = sb.ctx();
    ctx.ports.updates = Arc::new(FakeUpdates {
        held: Mutex::new(vec![]),
        always: true,
    });
    ctx.settings.wait_limit = std::time::Duration::ZERO;
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    let (exit, events) = run(&ctx, &request, &secrets, false);
    assert_eq!(exit, HelperExit::WaitTimeout);
    assert_eq!(
        result(&events),
        (ResultStatus::Refused, Some("wait_timeout".into()))
    );
    assert_untouched(&sb);
}

#[test]
fn stale_file_is_a_conflict_and_nothing_is_written() {
    let sb = Sandbox::new(true);
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    // L'utilisateur modifie customConfig/default.nix entre lecture et application.
    let edited = DEFAULT_NIX.replace("[ ]", "[ pkgs.git ]");
    crate::host::Host::set_mode(&host(), &sb.etc("customConfig"), 0o755).unwrap();
    std::fs::write(sb.etc("customConfig/default.nix"), &edited).unwrap();
    crate::host::Host::set_mode(&host(), &sb.etc("customConfig"), 0o555).unwrap();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Conflict);
    assert_eq!(
        result(&events),
        (ResultStatus::Refused, Some("stale_file".into()))
    );
    assert_eq!(
        sb.read("customConfig/default.nix").as_deref(),
        Some(edited.as_str())
    );
    assert!(!sb.etc("customConfig/GLF-Apps").exists());
    assert!(sb.log("calls.log").is_empty());
}

#[test]
fn whitelist_actions_and_protocol_are_enforced() {
    let sb = Sandbox::new(true);
    let ctx = sb.ctx();
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));

    // Fichier hors liste blanche.
    let mut bad = request.clone();
    bad.plan.panels[0]
        .files
        .push(glfos_panel_api::FileOp::Write {
            path: glfos_panel_api::NixosPath::new("configuration.nix").unwrap(),
            content: "{ }".into(),
            expected: glfos_panel_api::ExpectedFile::Absent,
        });
    let (exit, events) = run(&ctx, &bad, &secrets, false);
    assert_eq!(
        (exit, result(&events).1.as_deref()),
        (HelperExit::Refused, Some("not_allowed"))
    );

    // Action inconnue du handler.
    let mut bad = request.clone();
    bad.plan.panels[0]
        .actions
        .push(serde_json::json!({"type": "rm_rf", "path": "/"}));
    let (exit, events) = run(&ctx, &bad, &secrets, false);
    assert_eq!(
        (exit, result(&events).1.as_deref()),
        (HelperExit::Refused, Some("action_refused"))
    );

    // Index GLF-Apps falsifié.
    let mut bad = request.clone();
    if let glfos_panel_api::FileOp::Write { content, .. } = &mut bad.plan.wiring[0] {
        content.push_str("# extra\n");
    }
    let (exit, _) = run(&ctx, &bad, &secrets, false);
    assert_eq!(exit, HelperExit::Refused);

    // data_version différente.
    let mut bad = request.clone();
    bad.plan.panels[0].data_version += 1;
    let (exit, _) = run(&ctx, &bad, &secrets, false);
    assert_eq!(exit, HelperExit::Refused);

    // Nix invalide.
    let mut bad = request.clone();
    for op in &mut bad.plan.panels[0].files {
        if let glfos_panel_api::FileOp::Write { path, content, .. } = op {
            if path.as_str().ends_with("demo.nix") {
                *content = "syntax error".into();
            }
        }
    }
    let (exit, _) = run(&ctx, &bad, &secrets, false);
    assert_eq!(exit, HelperExit::Refused);

    // Sous-commande différente de la requête.
    let input = encode_helper_input(&request, &secrets).unwrap();
    let mut sink = VecEventSink::default();
    let exit = execute(
        &ctx,
        cli(HelperCommand::Immediate, false),
        &input,
        &mut sink,
    );
    assert_eq!(exit, HelperExit::Refused);

    // Version de protocole.
    let mut sink = VecEventSink::default();
    let line = br#"{"protocol":2,"command":"apply","plan":{}}"#;
    let exit = execute(&ctx, cli(HelperCommand::Apply, false), line, &mut sink);
    assert_eq!(exit, HelperExit::ProtocolMismatch);

    // Entrée trop grande : refusée avant tout traitement.
    let huge = vec![b' '; crate::run::max_input_bytes(&ctx) + 1];
    let mut sink = VecEventSink::default();
    assert_eq!(
        execute(&ctx, cli(HelperCommand::Apply, false), &huge, &mut sink),
        HelperExit::Refused
    );

    assert_untouched(&sb);
    assert!(sb.log("calls.log").is_empty());
}

#[test]
fn second_application_is_busy() {
    let sb = Sandbox::new(true);
    let ctx = sb.ctx();
    std::fs::create_dir_all(&sb.paths.run_dir).unwrap();
    let _held = crate::host::Host::try_lock(&host(), &sb.paths.helper_lock()).unwrap();
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    let (exit, events) = run(&ctx, &request, &secrets, false);
    assert_eq!(exit, HelperExit::Busy);
    assert_eq!(result(&events).1.as_deref(), Some("busy"));
    assert!(!sb.paths.last_apply().exists());
}

#[test]
fn dry_run_writes_and_rebuilds_nothing() {
    let sb = Sandbox::new(true);
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    let (exit, events) = run(&sb.ctx(), &request, &secrets, true);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert!(matches!(&events[0], Event::Warning { code, .. } if code == "dry_run"));
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::Log { line, .. } if line.contains("would run"))));
    assert_untouched(&sb);
    assert!(sb.log("calls.log").is_empty());
    assert!(!sb.paths.last_apply().exists());
    assert!(!sb.paths.state_dir.exists());
    assert!(!sb
        .paths
        .resolve(Path::new(demo::privileged::MARKER_FILE))
        .exists());
}

#[test]
fn pre_evaluation_failure_writes_nothing() {
    let sb = Sandbox::new(true);
    let mut ctx = sb.ctx();
    ctx.ports.nix = Arc::new(FakeNix { fail_eval: true });
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    let (exit, events) = run(&ctx, &request, &secrets, false);
    assert_eq!(exit, HelperExit::Refused);
    assert_eq!(result(&events).1.as_deref(), Some("pre_evaluation_failed"));
    assert_untouched(&sb);
    let mut ctx = sb.ctx();
    ctx.settings.pre_evaluation = PreEvaluation::Skip;
    ctx.ports.nix = Arc::new(FakeNix { fail_eval: true });
    assert_eq!(run(&ctx, &request, &secrets, false).0, HelperExit::Success);
}

#[test]
fn fallback_nixos_rebuild_without_glf_update() {
    let sb = Sandbox::new(false);
    std::fs::remove_file(sb.bin.join("glf-update")).unwrap();
    let mut backend = sb.demo();
    backend.set_message("Fallback");
    let (request, secrets) = sb.plan_for(&backend);
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::Warning { code, .. } if code == "fallback_rebuild")));
    let calls = sb.log("rebuild.log");
    assert!(calls.starts_with("switch --flake "), "{calls}");
    assert!(calls.trim_end().ends_with("/etc/nixos#GLF-OS"));
    // Le verrou de glf-update a été pris puis relâché.
    assert!(sb.paths.glf_update_lock.exists());

    // Échec du repli : fichiers restaurés.
    let mut backend = sb.demo();
    backend.set_message("Second");
    let before = sb.read("customConfig/GLF-Apps/demo/demo.nix");
    let (request, secrets) = sb.plan_for(&backend);
    sb.codes(&[1]);
    let (exit, _) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Failed);
    assert_eq!(sb.read("customConfig/GLF-Apps/demo/demo.nix"), before);
    assert_eq!(mode(&sb.etc("customConfig/GLF-Apps/demo/demo.nix")), 0o444);
}

#[test]
fn interrupted_application_is_recovered() {
    for mode in [RecoverMode::Restore, RecoverMode::Finish] {
        let sb = Sandbox::new(true);
        let mut ctx = sb.ctx();
        // glf-update répond toujours 75 : nos fichiers restent écrits (§5.9).
        sb.codes(&[75]);
        ctx.settings.max_retries = 0;
        let (request, secrets) = sb.plan_for(&changed_demo(&sb));
        let (exit, _) = run(&ctx, &request, &secrets, false);
        assert_eq!(exit, HelperExit::WaitTimeout);
        assert!(sb.paths.journal().exists());
        assert!(sb.read("customConfig/GLF-Apps/demo/demo.nix").is_some());

        // Une nouvelle application est refusée tant que la reprise n'est pas faite.
        let (exit, _) = run(&ctx, &request, &secrets, false);
        assert_eq!(exit, HelperExit::RecoveryNeeded);

        let mut sink = VecEventSink::default();
        let exit = execute(
            &ctx,
            Cli {
                command: Command::Recover(mode),
                dry_run: false,
            },
            b"",
            &mut sink,
        );
        assert_eq!(exit, HelperExit::Success, "{:#?}", sink.events);
        assert!(!sb.paths.journal().exists());
        match mode {
            RecoverMode::Restore => assert_untouched(&sb),
            RecoverMode::Finish => {
                assert!(sb.read("customConfig/GLF-Apps/demo/demo.nix").is_some());
                assert_eq!(sb.log("calls.log").lines().count(), 2);
            }
        }
    }
}

#[test]
fn immediate_actions() {
    let sb = Sandbox::new(false);
    let backend = sb.demo();
    let request = backend.immediate_marker_request("now").unwrap();
    let (exit, events) = run(&sb.ctx(), &request, &[], false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    let marker = sb.paths.resolve(Path::new(demo::privileged::MARKER_FILE));
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "now\n");
    assert!(sb.log("calls.log").is_empty());

    // Une action différée n'est pas acceptée en immédiat, et inversement.
    let mut bad = request.clone();
    bad.plan.panels[0].actions =
        vec![serde_json::json!({"type": "write_marker", "text": "x", "immediate": false})];
    assert_eq!(run(&sb.ctx(), &bad, &[], false).0, HelperExit::Refused);
    let mut bad = request.clone();
    bad.command = HelperCommand::Apply;
    assert_eq!(run(&sb.ctx(), &bad, &[], false).0, HelperExit::Refused);
}

#[test]
fn backups_are_rotated() {
    let sb = Sandbox::new(false);
    let mut ctx = sb.ctx();
    ctx.settings.backups_kept = 2;
    for i in 0..4 {
        let mut backend = sb.demo();
        backend.set_message(format!("Message {i}"));
        let (request, secrets) = sb.plan_for(&backend);
        assert_eq!(run(&ctx, &request, &secrets, false).0, HelperExit::Success);
    }
    assert_eq!(
        std::fs::read_dir(sb.paths.backups_dir()).unwrap().count(),
        2
    );
    assert_eq!(mode(&sb.paths.backups_dir()), 0o700);
}

#[test]
fn symlinks_in_glf_apps_are_refused() {
    let sb = Sandbox::new(false);
    let mut backend = sb.demo();
    backend.set_message("Hi");
    let (request, secrets) = sb.plan_for(&backend);
    let elsewhere = sb.paths.root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    crate::host::Host::set_mode(&host(), &sb.etc("customConfig"), 0o755).unwrap();
    std::os::unix::fs::symlink(&elsewhere, sb.etc("customConfig/GLF-Apps")).unwrap();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Refused, "{events:#?}");
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn command_line() {
    use crate::run::{parse_args, Parsed};
    let p = |a: &[&str]| parse_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(p(&["--version"]), Some(Parsed::Version));
    assert_eq!(
        p(&["apply", "--dry-run"]),
        Some(Parsed::Run(cli(HelperCommand::Apply, true)))
    );
    assert_eq!(
        p(&["recover", "finish"]),
        Some(Parsed::Run(Cli {
            command: Command::Recover(RecoverMode::Finish),
            dry_run: false
        }))
    );
    for bad in [
        &[][..],
        &["apply", "x"],
        &["--dry-run"],
        &["apply", "--plan", "/tmp/x"],
        &["recover"],
    ] {
        assert_eq!(p(bad), None, "{bad:?}");
    }
    assert_eq!(
        crate::rebuild::glf_update_args(
            Path::new("/run/glf-customizer/apply-1"),
            glfos_panel_api::RebuildMode::Boot
        ),
        ["--apply-config", "--staged", "/run/glf-customizer/apply-1"]
    );
}

#[test]
fn shipped_build_ignores_sandbox_variables() {
    let env = |name: &str| match name {
        "GLFOS_CC_ROOT" => Some("/tmp/evil".into()),
        "GLFOS_CC_PREEVAL" => Some("skip".into()),
        _ => None,
    };
    let ctx = crate::compose(env);
    if crate::TESTING {
        assert!(ctx.ports.paths.is_sandboxed());
        assert_eq!(ctx.settings.pre_evaluation, PreEvaluation::Skip);
    } else {
        assert!(!ctx.ports.paths.is_sandboxed());
        assert_eq!(ctx.settings.pre_evaluation, PreEvaluation::Run);
    }
}

// ------------------------------------------------ BUG-INTEG-00-002 (sécurité)

#[test]
fn preevaluation_workdir_is_random_private_and_owned() {
    use std::os::unix::fs::MetadataExt;
    let sb = Sandbox::new(true);
    let ctx = sb.ctx();
    let a = crate::rebuild::private_workdir(&ctx, "preeval-").unwrap();
    let b = crate::rebuild::private_workdir(&ctx, "preeval-").unwrap();
    assert_ne!(a.path(), b.path());
    assert_eq!(a.path().parent(), Some(sb.paths.run_dir.as_path()));
    assert!(!a
        .path()
        .to_string_lossy()
        .contains(&std::process::id().to_string()));
    let meta = std::fs::symlink_metadata(a.path()).unwrap();
    assert_eq!(meta.mode() & 0o7777, 0o700);
    assert_eq!(meta.uid(), crate::host::Host::uid(&host()));
}

#[test]
fn preevaluation_refuses_a_parent_writable_by_others() {
    use std::os::unix::fs::PermissionsExt;
    let sb = Sandbox::new(true);
    let ctx = sb.ctx();
    std::fs::create_dir_all(&sb.paths.run_dir).unwrap();
    std::fs::set_permissions(&sb.paths.run_dir, std::fs::Permissions::from_mode(0o777)).unwrap();
    assert!(crate::rebuild::private_workdir(&ctx, "preeval-").is_err());
}

#[test]
fn symlinks_prepared_at_the_old_predictable_paths_are_harmless() {
    let sb = Sandbox::new(true);
    let decoy = sb._tmp.path().join("decoy");
    std::fs::create_dir_all(&decoy).unwrap();
    let pid = std::process::id();
    std::fs::create_dir_all(&sb.paths.run_dir).unwrap();
    let old_run = sb.paths.run_dir.join(format!("preeval-{pid}"));
    std::os::unix::fs::symlink(&decoy, &old_run).unwrap();
    let old_tmp = std::env::temp_dir().join(format!("glfos-cc-preeval-{pid}"));
    let planted = std::os::unix::fs::symlink(&decoy, &old_tmp).is_ok();
    for dry_run in [true, false] {
        let mut ctx = sb.ctx();
        ctx.settings.pre_evaluation = PreEvaluation::Run;
        let (request, secrets) = sb.plan_for(&changed_demo(&sb));
        let (exit, events) = run(&ctx, &request, &secrets, dry_run);
        assert_eq!(exit, HelperExit::Success, "{events:#?}");
    }
    assert_eq!(std::fs::read_dir(&decoy).unwrap().count(), 0);
    if planted {
        let _ = std::fs::remove_file(&old_tmp);
    }
}

/// BUG-TEST-20-003 : un cache de nix corrompu (ou absent) ne bloque pas la
/// pré-évaluation, car `nix` reçoit un cache jetable et privé.
#[test]
fn preevaluation_gives_nix_a_private_disposable_cache() {
    use std::os::unix::fs::PermissionsExt;
    let sb = Sandbox::new(true);
    // « Cache de root » corrompu : le faux `nix` échoue s'il le voit utilisé.
    let corrupt = sb._tmp.path().join("root-cache");
    std::fs::create_dir_all(&corrupt).unwrap();
    std::fs::write(corrupt.join("fetcher-cache-v4.sqlite"), "not a database").unwrap();
    let seen = sb.bin.join("cache-seen");
    let script = format!(
        "#!/bin/sh\n\
         c=\"${{XDG_CACHE_HOME:-{corrupt}}}\"\n\
         if [ -e \"$c/fetcher-cache-v4.sqlite\" ] || [ ! -d \"$c\" ]; then\n\
           echo \"error: file is not a database (in '$c/fetcher-cache-v4.sqlite')\" >&2; exit 1\n\
         fi\n\
         stat -c '%a' \"$c\" > {seen}\n\
         echo \"$c\" >> {seen}\n\
         echo /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-nixos-system.drv\n",
        corrupt = corrupt.display(),
        seen = seen.display()
    );
    let nix = sb.bin.join("nix");
    std::fs::write(&nix, script).unwrap();
    std::fs::set_permissions(&nix, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut ctx = sb.ctx();
    ctx.settings.pre_evaluation = PreEvaluation::Run;
    ctx.settings.nix_tools = Some(glfos_system::command::Tools {
        nix,
        nix_instantiate: "/nonexistent".into(),
        nixfmt: "/nonexistent".into(),
    });
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    let (exit, events) = run(&ctx, &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    let seen = std::fs::read_to_string(&seen).unwrap();
    let mut lines = seen.lines();
    assert_eq!(lines.next(), Some("700"));
    let cache = std::path::PathBuf::from(lines.next().unwrap());
    assert!(cache.starts_with(&sb.paths.run_dir), "{cache:?}");
    // Jetable : supprimé avec le dossier de travail.
    assert!(!cache.exists());
}

// ------------------------------------------- BUG-INTEG-00-005 : taille des fichiers

#[test]
fn oversized_file_is_refused_before_analysis() {
    let sb = Sandbox::new(true);
    let (request, secrets) = sb.plan_for(&changed_demo(&sb));
    // Le fichier grossit après la lecture de l'interface : plus d'un Mio.
    let huge = format!("{DEFAULT_NIX}# {}\n", "word ".repeat(1024 * 1024 / 5 + 10));
    crate::host::Host::set_mode(&host(), &sb.etc("customConfig"), 0o755).unwrap();
    std::fs::write(sb.etc("customConfig/default.nix"), &huge).unwrap();
    crate::host::Host::set_mode(&host(), &sb.etc("customConfig"), 0o555).unwrap();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Refused, "{events:#?}");
    assert_eq!(
        result(&events),
        (ResultStatus::Refused, Some("invalid_plan".into()))
    );
    assert!(format!("{events:?}").contains("too large"), "{events:?}");
    assert!(!sb.etc("customConfig/GLF-Apps").exists());
    assert!(sb.log("calls.log").is_empty());
}

// ------------------------------- BUG-QA-03-005 : actions sous racine simulée

mod sandboxed_actions {
    use super::*;
    use crate::root::ActionRoot;
    use glfos_panel_api::{ActionError, RootSystem};
    use std::ffi::OsString;

    /// Programme introuvable où que ce soit : si le remappage échouait, rien de
    /// réel ne serait lancé (jamais de vrai `rm`, `pkill` ou `smbpasswd`).
    const STORE_RM: &str = "/nonexistent-store-glfos-cc/bin/rm";

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn fake_bin(sb: &Sandbox, name: &str) -> PathBuf {
        let dir = sb.paths.resolve(Path::new("/run/current-system/sw/bin"));
        std::fs::create_dir_all(&dir).unwrap();
        let log = sb.bin.join(format!("{name}.log"));
        write_exec(
            &dir.join(name),
            &format!("#!/bin/sh\necho \"$0 $*\" >> {}\n", log.display()),
        );
        log
    }

    #[test]
    fn programs_and_path_arguments_stay_in_the_sandbox() {
        let sb = Sandbox::new(false);
        let ctx = sb.ctx();
        let sys = ActionRoot::new(&ctx, false);
        let log = fake_bin(&sb, "rm");
        let root = sb.paths.resolve(Path::new("/"));
        let out = sys
            .run(
                Path::new(STORE_RM),
                &os(&[
                    "-rf",
                    "--one-file-system",
                    "--",
                    "/home/glfos-cc-no-such-user",
                    "--target=/home/other",
                ]),
                None,
            )
            .unwrap();
        assert!(out.success());
        let seen = std::fs::read_to_string(log).unwrap();
        let bin = sb.paths.resolve(Path::new("/run/current-system/sw/bin/rm"));
        assert!(seen.starts_with(&bin.display().to_string()), "{seen}");
        assert!(
            seen.contains(&format!("{}/home/glfos-cc-no-such-user", root.display())),
            "{seen}"
        );
        assert!(
            seen.contains(&format!("--target={}/home/other", root.display())),
            "{seen}"
        );
        // Aucun chemin réel : tout chemin vu est sous la racine du bac.
        for word in seen.split_whitespace().filter(|w| w.contains('/')) {
            let value = word.split_once('=').map_or(word, |(_, v)| v);
            assert!(value.starts_with(&root.display().to_string()), "{word}");
        }
    }

    #[test]
    fn a_program_missing_from_the_sandbox_is_not_run_from_outside() {
        let sb = Sandbox::new(false);
        let ctx = sb.ctx();
        let sys = ActionRoot::new(&ctx, false);
        // Pas de faux `rm` posé : échec « not run », jamais le vrai programme.
        let err = sys
            .run(
                Path::new(STORE_RM),
                &os(&["-rf", "/home/glfos-cc-no-such-user"]),
                None,
            )
            .unwrap_err();
        match err {
            ActionError::Command { program, .. } => {
                assert!(
                    program.starts_with(sb.paths.resolve(Path::new("/"))),
                    "{program:?}"
                )
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn dotdot_arguments_are_refused_and_dry_run_shows_the_sandbox_paths() {
        let sb = Sandbox::new(false);
        let ctx = sb.ctx();
        let sys = ActionRoot::new(&ctx, false);
        let log = fake_bin(&sb, "rm");
        assert!(matches!(
            sys.run(Path::new(STORE_RM), &os(&["/home/../etc"]), None),
            Err(ActionError::Refused(_))
        ));
        assert!(!log.exists());

        let dry = ActionRoot::new(&ctx, true);
        dry.run(
            Path::new(STORE_RM),
            &os(&["/home/glfos-cc-no-such-user"]),
            None,
        )
        .unwrap();
        let mut sink = VecEventSink::default();
        dry.flush(&mut sink);
        let text = format!("{:?}", sink.events);
        let root = sb.paths.resolve(Path::new("/"));
        assert!(text.contains(&format!("{}/home/glfos-cc-no-such-user", root.display())));
        assert!(!log.exists());
    }
}

// ------------------------------------------- EditKeys (REQ-IMPL-14-001)

fn edit_keys_panel(
    panel: &str,
    section: glfos_panel_api::StateSection,
    key: &str,
    value: glfos_panel_api::KeyValue,
    expected: glfos_panel_api::ExpectedFile,
) -> glfos_core::entity::PanelPlan {
    let data_version = glfos_registry::descriptors()
        .iter()
        .find(|d| d.id == panel)
        .map(|d| d.data_version)
        .unwrap();
    glfos_core::entity::PanelPlan {
        panel: panel.to_owned(),
        data_version,
        files: vec![glfos_panel_api::FileOp::EditKeys {
            path: glfos_panel_api::NixosPath::new("glf-customizer-state.nix").unwrap(),
            section,
            set: [(key.to_owned(), value)].into(),
            remove: vec![],
            expected,
        }],
        actions: vec![],
    }
}

#[test]
fn two_panels_edit_the_state_file_in_one_application() {
    use glfos_panel_api::{ExpectedFile, KeyValue, StateSection};
    const STATE: &str = "# Etat durable de GLF Customizer. Ce fichier n'est pas un module NixOS.\n{\n  format = \"glf-customizer-state-v1\";\n  profile = \"studio\";\n  overrides = {\n    \"gaming.enable\" = true;\n  };\n}\n";
    let sb = Sandbox::new(false);
    // Sans glf-update, le helper écrit lui-même le fichier d'état (sinon il le prépare pour glf-update).
    std::fs::remove_file(sb.bin.join("glf-update")).unwrap();
    std::fs::write(sb.etc("glf-customizer-state.nix"), STATE).unwrap();
    let (mut request, secrets) = sb.plan_for(&changed_demo(&sb));
    let expected = ExpectedFile::from_content(Some(STATE.as_bytes()));
    request.plan.panels.push(edit_keys_panel(
        "about",
        StateSection::Advanced,
        "hostname",
        KeyValue::Text("salon".into()),
        expected.clone(),
    ));
    request.plan.panels.push(edit_keys_panel(
        "users",
        StateSection::Advanced,
        "accounts",
        KeyValue::Text("ana".into()),
        expected.clone(),
    ));
    request.plan.panels.push(edit_keys_panel(
        "customization",
        StateSection::Overrides,
        "office.enable",
        KeyValue::Bool(true),
        expected,
    ));
    request.plan.panels.sort_by(|a, b| a.panel.cmp(&b.panel));
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    let state = sb.read("glf-customizer-state.nix").unwrap();
    assert!(state.contains("profile = \"studio\""), "{state}");
    assert!(state.contains("\"gaming.enable\" = true"), "{state}");
    assert!(state.contains("\"office.enable\" = true"), "{state}");
    assert!(state.contains("\"hostname\" = \"salon\""), "{state}");
    assert!(state.contains("\"accounts\" = \"ana\""), "{state}");
}

#[test]
fn edit_keys_on_a_changed_state_file_is_a_conflict() {
    use glfos_panel_api::{ExpectedFile, KeyValue, StateSection};
    let sb = Sandbox::new(true);
    std::fs::write(sb.etc("glf-customizer-state.nix"), "other").unwrap();
    let (mut request, secrets) = sb.plan_for(&changed_demo(&sb));
    request.plan.panels.push(edit_keys_panel(
        "about",
        StateSection::Advanced,
        "hostname",
        KeyValue::Text("salon".into()),
        ExpectedFile::Absent,
    ));
    request.plan.panels.sort_by(|a, b| a.panel.cmp(&b.panel));
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Conflict, "{events:#?}");
    assert_eq!(
        sb.read("glf-customizer-state.nix").as_deref(),
        Some("other")
    );
}

#[test]
fn edit_keys_on_an_unknown_format_is_refused_and_the_file_kept() {
    use glfos_panel_api::{ExpectedFile, KeyValue, StateSection};
    const FUTURE: &str = "{\n  format = \"glf-customizer-state-v2\";\n}\n";
    let sb = Sandbox::new(true);
    std::fs::write(sb.etc("glf-customizer-state.nix"), FUTURE).unwrap();
    let (mut request, secrets) = sb.plan_for(&changed_demo(&sb));
    request.plan.panels.push(edit_keys_panel(
        "about",
        StateSection::Advanced,
        "hostname",
        KeyValue::Text("salon".into()),
        ExpectedFile::from_content(Some(FUTURE.as_bytes())),
    ));
    request.plan.panels.sort_by(|a, b| a.panel.cmp(&b.panel));
    let (exit, _) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Refused);
    assert_eq!(sb.read("glf-customizer-state.nix").as_deref(), Some(FUTURE));
}
