//! Lancement du helper par `pkexec` (`PkexecExecutor`, spec §5.1 étape 5,
//! §5.5, §8.1) avec le faux `pkexec` de `tests/fixtures/bin/` et un faux
//! helper. Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};

use common::{install_fake, sandbox, write_script};
use glfos_core::contract::{ExecutionOptions, ExecutionOutcome, PrivilegedExecutor};
use glfos_core::entity::{ApplyPlan, ApplyRequest, HelperCommand, HelperExit};
use glfos_core::SystemPaths;
use glfos_panel_api::{Event, LogStream, RebuildMode, Secret, SecretId, VecEventSink};
use glfos_system::executor::PkexecExecutor;
use secrecy::SecretString;

const SECRET_VALUE: &str = "Sup3r-s3cret-P@ss";

struct Bench {
    tmp: tempfile::TempDir,
    paths: SystemPaths,
}

impl Bench {
    /// Faux pkexec (copié), faux helper qui recopie son entrée et ses
    /// arguments, émet deux événements et sort avec le code de `code`.
    fn new(helper_body: &str) -> Bench {
        let tmp = sandbox();
        let bin = tmp.path().join("bin");
        let pkexec = install_fake(&bin, "pkexec");
        let helper = bin.join("helper");
        let sh = which("sh");
        write_script(
            &helper,
            &format!(
                "#!{sh}\ndir=$(dirname \"$0\")\ncat > \"$dir/stdin.txt\"\nprintf '%s\\n' \"$@\" > \"$dir/args.txt\"\n{helper_body}\n",
                sh = sh.display()
            ),
        );
        let mut paths = SystemPaths::under_root(tmp.path());
        paths.pkexec = pkexec;
        paths.helper = helper;
        Bench { tmp, paths }
    }

    fn bin(&self, name: &str) -> PathBuf {
        self.tmp.path().join("bin").join(name)
    }

    fn conf(&self, content: &str) {
        std::fs::write(self.bin("fake-pkexec.env"), content).unwrap();
    }

    fn run(&self, dry_run: bool) -> (ExecutionOutcome, Vec<Event>) {
        let mut plan = ApplyPlan {
            rebuild: RebuildMode::Switch,
            ..ApplyPlan::default()
        };
        let id = SecretId::new("demo-password").unwrap();
        plan.secrets.push(id.clone());
        let request = ApplyRequest::new(HelperCommand::Apply, plan);
        let secrets = [Secret::new(id, SecretString::from(SECRET_VALUE.to_owned()))];
        let mut sink = VecEventSink::default();
        let outcome = PkexecExecutor::new(&self.paths)
            .execute(&request, &secrets, ExecutionOptions { dry_run }, &mut sink)
            .unwrap();
        (outcome, sink.events)
    }
}

fn which(name: &str) -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|d| d.join(name))
        .find(|p| glfos_system::command::is_executable(p))
        .unwrap_or_else(|| panic!("{name} in PATH"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

const EMIT: &str = r#"echo '{"type":"step","id":"stage","label":"Staging"}'
echo 'not json'
echo 'warning on stderr' >&2"#;

#[test]
fn plan_and_secrets_go_through_stdin_never_argv() {
    let bench = Bench::new(&format!("{EMIT}\nexit 0"));
    bench.conf(&format!(
        "FAKE_PKEXEC_LOG={}\n",
        bench.bin("pkexec.log").display()
    ));
    let (outcome, events) = bench.run(false);
    assert_eq!(outcome, ExecutionOutcome::Exited(HelperExit::Success));

    let stdin = read(&bench.bin("stdin.txt"));
    let mut lines = stdin.lines();
    let request: serde_json::Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(request["command"], "apply");
    assert_eq!(request["plan"]["secrets"][0], "demo-password");
    assert!(!lines.clone().next().unwrap().is_empty());
    assert!(lines.next().unwrap().contains(SECRET_VALUE));
    assert!(!stdin.lines().next().unwrap().contains(SECRET_VALUE));

    let argv = read(&bench.bin("pkexec.log"));
    assert!(!argv.contains(SECRET_VALUE), "secret in argv: {argv}");
    assert_eq!(read(&bench.bin("args.txt")), "apply\n", "helper arguments");
    assert!(argv.starts_with(&bench.paths.helper.display().to_string()));

    // Événements relayés : JSON valide → événement, autre ligne → journal.
    assert!(events.contains(&Event::Step {
        id: "stage".into(),
        label: "Staging".into()
    }));
    assert!(events.contains(&Event::Log {
        stream: LogStream::Stdout,
        line: "not json".into()
    }));
    assert!(events.contains(&Event::Log {
        stream: LogStream::Stderr,
        line: "warning on stderr".into()
    }));
    for event in &events {
        assert!(!format!("{event:?}").contains(SECRET_VALUE));
    }
}

#[test]
fn dry_run_is_the_last_argument() {
    let bench = Bench::new("exit 0");
    bench.run(true);
    assert_eq!(read(&bench.bin("args.txt")), "apply\n--dry-run\n");
}

#[test]
fn pkexec_126_and_127_mean_authentication_cancelled_and_helper_not_run() {
    for code in [126, 127] {
        let bench = Bench::new("exit 0");
        bench.conf(&format!("FAKE_PKEXEC_CODE={code}\n"));
        let (outcome, _events) = bench.run(false);
        assert_eq!(outcome, ExecutionOutcome::AuthenticationCancelled, "{code}");
        assert!(!bench.bin("stdin.txt").exists(), "helper ran ({code})");
    }
}

#[test]
fn every_helper_exit_code_is_reported() {
    for exit in [
        HelperExit::Success,
        HelperExit::Failed,
        HelperExit::Refused,
        HelperExit::Conflict,
        HelperExit::ProtocolMismatch,
        HelperExit::Busy,
        HelperExit::RetryNeeded,
        HelperExit::WaitTimeout,
        HelperExit::RecoveryNeeded,
        HelperExit::Internal,
        HelperExit::Usage,
    ] {
        let bench = Bench::new(&format!("exit {}", exit.code()));
        let (outcome, _) = bench.run(false);
        assert_eq!(outcome, ExecutionOutcome::Exited(exit));
    }
}

#[test]
fn unknown_code_crash_and_cut_output_are_abnormal() {
    let bench = Bench::new("exit 42");
    assert!(matches!(bench.run(false).0, ExecutionOutcome::Abnormal(_)));

    let bench =
        Bench::new("echo '{\"type\":\"step\",\"id\":\"stage\",\"label\":\"x\"}'\nkill -9 $$");
    let (outcome, events) = bench.run(false);
    assert!(
        matches!(outcome, ExecutionOutcome::Abnormal(ref d) if d.contains("signal")),
        "{outcome:?}"
    );
    assert_eq!(events.len(), 1);

    // Sortie coupée en cours de route : les lignes reçues sont gardées, le
    // code de fin fait foi.
    let bench = Bench::new("echo '{\"type\":\"step\",\"id\":\"stage\",\"label\":\"x\"}'\nexec >&- 2>&-\nsleep 0.2\nexit 1");
    let (outcome, events) = bench.run(false);
    assert_eq!(outcome, ExecutionOutcome::Exited(HelperExit::Failed));
    assert_eq!(events.len(), 1);
}

#[test]
fn helper_that_does_not_read_stdin_does_not_hang() {
    let bench = Bench::new("exit 0");
    // Le faux helper lit son entrée ; ici pkexec refuse avant de lancer le
    // helper : l'écriture du plan sur un tube fermé ne doit pas bloquer.
    bench.conf("FAKE_PKEXEC_CODE=126\n");
    let (outcome, _) = bench.run(false);
    assert_eq!(outcome, ExecutionOutcome::AuthenticationCancelled);
}

#[test]
fn relative_helper_path_is_refused_before_pkexec() {
    let mut bench = Bench::new("exit 0");
    bench.paths.helper = PathBuf::from("glfos-control-center-helper");
    let request = ApplyRequest::new(HelperCommand::Apply, ApplyPlan::default());
    let err = PkexecExecutor::new(&bench.paths)
        .execute(
            &request,
            &[],
            ExecutionOptions::default(),
            &mut VecEventSink::default(),
        )
        .unwrap_err();
    assert!(err.to_string().contains("absolute"), "{err}");
}

#[test]
fn clear_env_mode_keeps_only_sandbox_variables() {
    let bench = Bench::new("env > \"$dir/env.txt\"\nexit 0");
    bench.conf("FAKE_PKEXEC_CLEAR_ENV=1\nexport GLFOS_CC_ROOT=/sandbox\n");
    bench.run(false);
    let env = read(&bench.bin("env.txt"));
    assert!(env.contains("GLFOS_CC_ROOT=/sandbox"), "{env}");
    assert!(!env.contains("CARGO_MANIFEST_DIR"), "{env}");
}
