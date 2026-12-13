//! Bac à sable des tests boîte noire du helper (TEST-02).
//!
//! Le contexte du helper est construit **à la main** sur un dossier
//! temporaire (`SystemPaths::under_root`) : aucun chemin du vrai système
//! n'est utilisé, avec ou sans la feature `testing`. Faux glf-update et faux
//! nixos-rebuild de `tests/fixtures/bin/`, vrai `flock`, vrai
//! `nix-instantiate --parse`, pré-évaluation sautée.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use glfos_core::contract::{NixEvaluator, PortError, Ports};
use glfos_core::entity::{encode_helper_input, ApplyRequest, HelperCommand, HelperExit};
use glfos_core::usecase::{self, PanelSubmission};
use glfos_core::SystemPaths;
use glfos_helper::host::SysHost;
use glfos_helper::{execute, Cli, Command, Context, PreEvaluation, Settings};
use glfos_nix::editor::GlfosNixEditor;
use glfos_panel_api::secrecy::SecretString;
use glfos_panel_api::{
    Contribution, Event, ExpectedFile, FileOp, NixosPath, RebuildMode, ResultStatus, Secret,
    SecretId, VecEventSink,
};
use glfos_registry::cores::glfos_panel_demo as demo;
use glfos_system::fs::LocalFileSystem;
use glfos_system::update_monitor::GlfUpdateMonitor;

pub const FLAKE: &str =
    "# GLF-FLAKE-SCHEMA: 2\n{ outputs = { ... }: { nixosConfigurations.\"GLF-OS\" = { }; }; }\n";
pub const CONFIGURATION: &str =
    "{ ... }:\n{\n  imports = [ ./hardware-configuration.nix ./customConfig ];\n}\n";
pub const DEFAULT_NIX: &str = "{ lib, config, pkgs, pkgs-unstable, ... }:\n\n{\n  environment.systemPackages = [ ];\n\n  # Add your custom configuration here ↓\n}\n";
pub const CUSTOMIZED: &str =
    "{ lib, ... }:\n{\n  # >>> glf-customizer managed >>>\n  # <<< glf-customizer managed <<<\n}\n";
pub const STATE: &str = "{ }\n";

/// Valeur secrète des tests : ne doit apparaître nulle part.
pub const SECRET_VALUE: &str = "Tr3s-S3cret-Pin-4242";

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `nix-instantiate --parse` du `PATH` (environnement `nix develop`).
pub struct PathNix;

impl NixEvaluator for PathNix {
    fn parse_check(&self, source: &str) -> Result<(), PortError> {
        use std::io::Write;
        let nix = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("nix-instantiate"))
            .find(|p| p.is_file())
            .ok_or_else(|| PortError::Unavailable("nix-instantiate".into()))?;
        let mut child = std::process::Command::new(nix)
            .args(["--parse", "-"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| PortError::Other(e.to_string()))?;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(source.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        if out.status.success() {
            Ok(())
        } else {
            Err(PortError::Parse {
                what: "nix".into(),
                message: String::from_utf8_lossy(&out.stderr).into_owned(),
            })
        }
    }
    fn eval_json(&self, _: &str) -> Result<serde_json::Value, PortError> {
        Err(PortError::NotImplemented("eval_json"))
    }
    fn toplevel_drv_path(&self, _: &Path, _: &str) -> Result<String, PortError> {
        Err(PortError::NotImplemented(
            "pre-evaluation is skipped in tests",
        ))
    }
}

pub struct Sandbox {
    pub tmp: tempfile::TempDir,
    pub paths: SystemPaths,
    pub bin: PathBuf,
}

pub fn write_exec(path: &Path, content: &[u8]) {
    write_exec_bytes(path, content);
}

pub fn mode(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .unwrap()
        .permissions()
        .mode()
        & 0o7777
}

impl Sandbox {
    /// Système GLF OS minimal, `customConfig/` en lecture seule (0555).
    pub fn new() -> Sandbox {
        let tmp = tempfile::Builder::new()
            .prefix("glfos-cc-test02-helper-")
            .tempdir()
            .unwrap();
        let mut paths = SystemPaths::under_root(tmp.path());
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for name in ["glf-update", "nixos-rebuild"] {
            let src = repo_root().join("tests/fixtures/bin").join(name);
            write_exec(&bin.join(name), &std::fs::read(src).unwrap());
        }
        // Le helper n'hérite pas forcément de notre environnement : les faux
        // programmes lisent leur configuration à côté d'eux.
        std::fs::write(
            bin.join("fake-glf-update.env"),
            format!("GLFOS_CC_ROOT={}\n", tmp.path().display()),
        )
        .unwrap();
        std::fs::write(
            bin.join("fake-nixos-rebuild.env"),
            format!("GLFOS_CC_ROOT={}\n", tmp.path().display()),
        )
        .unwrap();
        paths.glf_update = bin.join("glf-update");
        let etc = &paths.etc_nixos;
        std::fs::create_dir_all(etc.join("customConfig")).unwrap();
        for (name, content) in [
            ("flake.nix", FLAKE),
            ("configuration.nix", CONFIGURATION),
            ("customized.nix", CUSTOMIZED),
            ("glf-customizer-state.nix", STATE),
            ("customConfig/default.nix", DEFAULT_NIX),
        ] {
            std::fs::write(etc.join(name), content).unwrap();
        }
        std::fs::create_dir_all(paths.resolve(Path::new("/run/lock"))).unwrap();
        std::fs::create_dir_all(&paths.staging_root).unwrap();
        std::fs::set_permissions(&paths.staging_root, std::fs::Permissions::from_mode(0o755))
            .unwrap();
        std::fs::set_permissions(
            etc.join("customConfig"),
            std::fs::Permissions::from_mode(0o555),
        )
        .unwrap();
        Sandbox { tmp, paths, bin }
    }

    pub fn etc(&self, rel: &str) -> PathBuf {
        self.paths.etc_nixos.join(rel)
    }

    pub fn read(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.etc(rel)).ok()
    }

    /// Configuration du faux glf-update (ajoutée au fichier `.env`).
    pub fn glf_update_conf(&self, line: &str) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(self.bin.join("fake-glf-update.env"))
            .unwrap();
        writeln!(f, "{line}").unwrap();
    }

    pub fn nixos_rebuild_conf(&self, line: &str) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(self.bin.join("fake-nixos-rebuild.env"))
            .unwrap();
        writeln!(f, "{line}").unwrap();
    }

    /// Codes successifs du faux glf-update.
    pub fn glf_update_codes(&self, codes: &[&str]) {
        let file = self.tmp.path().join("glf-update.codes");
        std::fs::write(&file, codes.join("\n") + "\n").unwrap();
        self.glf_update_conf(&format!("FAKE_GLF_UPDATE_CODES_FILE={}", file.display()));
    }

    pub fn glf_update_calls(&self) -> String {
        std::fs::read_to_string(self.tmp.path().join("fake-glf-update.calls")).unwrap_or_default()
    }

    pub fn nixos_rebuild_calls(&self) -> String {
        std::fs::read_to_string(self.tmp.path().join("fake-nixos-rebuild.calls"))
            .unwrap_or_default()
    }

    pub fn ports(&self) -> Ports {
        let mut ports = Ports::unimplemented(self.paths.clone());
        ports.fs = Arc::new(LocalFileSystem::strict());
        ports.nix = Arc::new(PathNix);
        ports.updates = Arc::new(GlfUpdateMonitor::new(&self.paths));
        ports
    }

    pub fn settings(&self) -> Settings {
        Settings {
            poll_interval: Duration::from_millis(20),
            nixos_rebuild: self.bin.join("nixos-rebuild"),
            pre_evaluation: PreEvaluation::Skip,
            ..Settings::default()
        }
    }

    pub fn ctx_with(&self, settings: Settings) -> Context {
        Context {
            ports: self.ports(),
            editor: Box::new(GlfosNixEditor),
            host: Box::new(SysHost {
                journal_socket: self.tmp.path().join("no-journal-socket"),
            }),
            descriptors: glfos_registry::descriptors(),
            handlers: glfos_registry::handlers(),
            settings,
        }
    }

    pub fn ctx(&self) -> Context {
        self.ctx_with(self.settings())
    }

    fn p(rel: &str) -> NixosPath {
        NixosPath::new(rel).unwrap()
    }

    /// Fichier tel qu'il est sur le disque, pour l'empreinte attendue.
    pub fn expected(&self, rel: &str) -> ExpectedFile {
        ExpectedFile::from_content(std::fs::read(self.etc(rel)).ok().as_deref())
    }

    /// Contribution du panneau demo : son `.nix`, son `settings.json`, et
    /// les actions données.
    pub fn demo_contribution(
        &self,
        message: &str,
        actions: Vec<serde_json::Value>,
        with_pin: bool,
    ) -> Contribution {
        let nix = format!(
            "# glfos-control-center: panel=demo version=1\n{{ ... }}:\n\n{{\n  environment.etc.\"glfos-demo.txt\".text = \"{message}\";\n}}\n"
        );
        let settings = format!("{{\"panel\":\"demo\",\"data_version\":1,\"settings\":{{\"message\":\"{message}\"}}}}\n");
        Contribution {
            files: vec![
                FileOp::Write {
                    path: Self::p("customConfig/GLF-Apps/demo/demo.nix"),
                    content: nix,
                    expected: self.expected("customConfig/GLF-Apps/demo/demo.nix"),
                },
                FileOp::Write {
                    path: Self::p("customConfig/GLF-Apps/demo/settings.json"),
                    content: settings,
                    expected: self.expected("customConfig/GLF-Apps/demo/settings.json"),
                },
            ],
            actions,
            rebuild: RebuildMode::Switch,
            secrets: if with_pin {
                vec![Secret::new(
                    SecretId::new("demo:pin").unwrap(),
                    SecretString::from(SECRET_VALUE.to_owned()),
                )]
            } else {
                vec![]
            },
        }
    }

    /// Plan assemblé par les cas d'usage de l'interface (§5.1, étapes 1 à 3).
    pub fn plan(&self, contribution: Contribution) -> (ApplyRequest, Vec<Secret>) {
        let ports = self.ports();
        let descriptors = glfos_registry::descriptors();
        let wiring = usecase::read_wiring(ports.fs.as_ref(), &self.paths, &descriptors).unwrap();
        let submission = PanelSubmission {
            descriptor: &demo::DESCRIPTOR,
            contribution,
            migrations: vec![],
        };
        let plan =
            usecase::assemble(vec![submission], &descriptors, &wiring, &GlfosNixEditor).unwrap();
        usecase::validate_plan(
            &plan.plan,
            &usecase::Whitelist::new(&descriptors),
            ports.nix.as_ref(),
        )
        .unwrap();
        (plan.request(), plan.secrets)
    }

    /// Plan valide par défaut : message, marqueur après reconstruction,
    /// empreinte du PIN.
    pub fn default_plan(&self) -> (ApplyRequest, Vec<Secret>) {
        self.plan(self.demo_contribution(
            "Hello from TEST-02",
            vec![
                serde_json::json!({"type": "write_marker", "text": "applied"}),
                serde_json::json!({"type": "write_secret_digest", "secret": "demo:pin"}),
            ],
            true,
        ))
    }

    /// Tout le contenu texte du bac à sable (pour y chercher un secret).
    pub fn all_bytes(&self) -> Vec<(PathBuf, Vec<u8>)> {
        fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for e in entries.flatten() {
                let path = e.path();
                let meta = std::fs::symlink_metadata(&path).unwrap();
                if meta.is_dir() {
                    walk(&path, out);
                } else if meta.is_file() {
                    if let Ok(c) = std::fs::read(&path) {
                        out.push((path, c));
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(self.tmp.path(), &mut out);
        out
    }

    /// Instantané des fichiers de `/etc/nixos` et de l'état (contenu).
    pub fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut all: Vec<_> = self
            .all_bytes()
            .into_iter()
            .filter(|(p, _)| {
                p.starts_with(&self.paths.etc_nixos) || p.starts_with(&self.paths.state_dir)
            })
            .collect();
        all.sort();
        all
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // Droits rendus pour que le dossier temporaire puisse être supprimé.
        fn open(dir: &Path) {
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755));
            if let Ok(entries) = std::fs::read_dir(dir) {
                for e in entries.flatten() {
                    if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        open(&e.path());
                    }
                }
            }
        }
        open(self.tmp.path());
    }
}

pub fn cli(command: HelperCommand, dry_run: bool) -> Cli {
    Cli {
        command: Command::Request(command),
        dry_run,
    }
}

/// Exécute une requête et renvoie le code et les événements.
pub fn run(
    ctx: &Context,
    request: &ApplyRequest,
    secrets: &[Secret],
    dry_run: bool,
) -> (HelperExit, Vec<Event>) {
    let input = encode_helper_input(request, secrets).unwrap();
    run_raw(ctx, cli(request.command, dry_run), &input)
}

pub fn run_raw(ctx: &Context, cli: Cli, input: &[u8]) -> (HelperExit, Vec<Event>) {
    let mut sink = VecEventSink::default();
    let exit = execute(ctx, cli, input, &mut sink);
    check_protocol(&sink.events, exit);
    (exit, sink.events)
}

/// Événements conformes à `docs/protocol/events.md` : un seul `result`,
/// toujours le dernier ; identifiants d'étapes, raisons d'attente,
/// avertissements et raisons de résultat connus ; statut cohérent avec le
/// code de sortie (`exit-codes.md`).
pub fn check_protocol(events: &[Event], exit: HelperExit) {
    const STEPS: &[&str] = &[
        "validate",
        "pre_evaluate",
        "wait_update",
        "write",
        "stage",
        "rebuild",
        "actions",
        "restore",
    ];
    const REASONS: &[&str] = &[
        "boot_mode",
        "invalid_plan",
        "not_allowed",
        "action_refused",
        "stale_file",
        "protocol_mismatch",
        "busy",
        "pre_evaluation_failed",
        "rebuild_failed",
        "staging_refused",
        "retry_needed",
        "wait_timeout",
        "recovery_needed",
        "internal_error",
        "not_implemented",
        "action_failed",
    ];
    const WARNINGS: &[&str] = &["action_failed", "fallback_rebuild", "dry_run"];
    let results = events
        .iter()
        .filter(|e| matches!(e, Event::Result { .. }))
        .count();
    assert_eq!(results, 1, "exactly one result: {events:#?}");
    for event in events {
        // Chaque événement est une ligne JSON valide, relisible.
        let line = event.to_json_line();
        assert!(!line.contains('\n'));
        assert_eq!(&Event::from_json_line(&line).unwrap(), event);
        match event {
            Event::Step { id, .. } => assert!(STEPS.contains(&id.as_str()), "step {id}"),
            Event::Warning { code, .. } => {
                assert!(WARNINGS.contains(&code.as_str()), "warning {code}")
            }
            Event::Waiting { reason, .. } => {
                let r = serde_json::to_value(reason).unwrap();
                assert!(
                    r == "glf_update_running" || r == "glf_update_retry",
                    "waiting {r}"
                );
            }
            _ => {}
        }
    }
    let Some(Event::Result { status, reason, .. }) = events.last() else {
        panic!("last event is not a result: {events:#?}");
    };
    if let Some(r) = reason {
        assert!(REASONS.contains(&r.as_str()), "reason {r}");
    }
    let expected: &[ResultStatus] = match exit.code() {
        0 => &[ResultStatus::Success],
        1 | 6 => &[ResultStatus::Failure],
        10 => &[ResultStatus::Failure, ResultStatus::Refused],
        _ => &[ResultStatus::Refused],
    };
    assert!(expected.contains(status), "{exit:?} with {status:?}");
}

pub fn result(events: &[Event]) -> (ResultStatus, Option<String>) {
    match events.last() {
        Some(Event::Result { status, reason, .. }) => (*status, reason.clone()),
        other => panic!("last event is not a result: {other:?}"),
    }
}

pub fn has_waiting(events: &[Event], reason: &str) -> bool {
    events.iter().any(|e| match e {
        Event::Waiting { reason: r, .. } => serde_json::to_value(r).unwrap() == reason,
        _ => false,
    })
}

pub fn has_warning(events: &[Event], code: &str) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::Warning { code: c, .. } if c == code))
}

/// Crée un exécutable **dans un processus fils** (`sh -c 'cat > …'`).
///
/// Écrit depuis le processus de test, le fichier serait ouvert en écriture
/// quand un autre test fait un `fork` : le fils hérite du descripteur
/// jusqu'à son `exec`, et lancer le script échoue alors par intermittence
/// avec `ETXTBSY` (« Text file busy »). Ici, aucun descripteur du fichier
/// n'existe jamais dans le processus de test.
pub fn write_exec_bytes(path: &Path, content: &[u8]) {
    use std::io::Write;
    let sh = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("sh"))
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("/bin/sh"));
    let mut child = std::process::Command::new(sh)
        .args(["-c", "cat > \"$1\" && chmod 0755 \"$1\"", "sh"])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(content).unwrap();
    assert!(child.wait().unwrap().success(), "{}", path.display());
}

/// Vrai si un `flock` pris ici (ou, avec `external`, par un processus fils
/// `flock(1)`) apparaît dans `/proc/locks` avec le bon périphérique et le bon
/// inode. Ce n'est pas le cas dans le bac à sable de `nix build`
/// (BUG-INTEG-00-003) : les tests de verrou se sautent alors, avec un message,
/// au lieu d'échouer. Les assertions des tests restent intactes.
pub fn proc_locks_show_flock(external: bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::Builder::new()
        .prefix("glfos-cc-probe-")
        .tempdir()
        .expect("temporary directory");
    let path = dir.path().join("probe.lock");
    let file = std::fs::File::create(&path).unwrap();
    let meta = file.metadata().unwrap();
    let needle = format!(
        "{:02x}:{:02x}:{}",
        rustix::fs::major(meta.dev()),
        rustix::fs::minor(meta.dev()),
        meta.ino()
    );
    let mut holder = None;
    if external {
        holder = std::process::Command::new("bash")
            .args([
                "-c",
                "exec 9>\"$1\"; flock --nonblock 9 && sleep 5",
                "probe",
            ])
            .arg(&path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok();
    } else {
        rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive).unwrap();
    }
    let start = std::time::Instant::now();
    let mut seen = false;
    while start.elapsed() < std::time::Duration::from_secs(2) {
        let locks = std::fs::read_to_string("/proc/locks").unwrap_or_default();
        if locks.lines().any(|l| l.contains(&needle)) {
            seen = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if let Some(mut child) = holder {
        let _ = child.kill();
        let _ = child.wait();
    }
    seen
}

/// Saute le test (retour anticipé) si les verrous ne sont pas visibles dans
/// `/proc/locks`.
#[macro_export]
macro_rules! skip_unless_locks_visible {
    ($external:expr) => {
        if !$crate::common::proc_locks_show_flock($external) {
            eprintln!(
                "/proc/locks ne montre pas les verrous (bac à sable de build ?) : test sauté"
            );
            return;
        }
    };
}
