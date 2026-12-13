//! Commandes externes (spec §5.8 « Limites », §8.1) : chemin absolu
//! obligatoire, sans shell, délai qui tue aussi les descendants, sortie
//! plafonnée, entrée standard transmise. Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::{Duration, Instant};

use common::{sandbox, write_script};
use glfos_core::contract::PortError;
use glfos_system::command::{run, run_checked, run_streaming, CommandSpec, OutputStream};

fn sh() -> std::path::PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|d| d.join("sh"))
        .find(|p| glfos_system::command::is_executable(p))
        .expect("sh in PATH")
}

#[test]
fn relative_program_is_refused_without_path_lookup() {
    let err = run(CommandSpec::new("sh").arg("-c").arg("true")).unwrap_err();
    assert!(err.to_string().contains("absolute"), "{err}");
}

#[test]
fn missing_program_is_unavailable() {
    let err = run(CommandSpec::new("/nonexistent/glfos-cc/prog")).unwrap_err();
    assert!(matches!(err, PortError::Unavailable(_)), "{err:?}");
}

#[test]
fn arguments_are_passed_verbatim_without_shell() {
    let tmp = sandbox();
    let script = tmp.path().join("echo-args");
    write_script(
        &script,
        &format!(
            "#!{}\nfor a in \"$@\"; do printf '[%s]\\n' \"$a\"; done\n",
            sh().display()
        ),
    );
    let tricky = ["a b", "$(touch pwned)", "; rm -rf /", "`id`", "\"'"];
    let out = run_checked(CommandSpec::new(&script).args(tricky)).unwrap();
    let expected: String = tricky.iter().map(|a| format!("[{a}]\n")).collect();
    assert_eq!(out.stdout_text(), expected);
    assert!(!tmp.path().join("pwned").exists());
}

#[test]
fn stdin_is_delivered_and_exit_code_reported() {
    let out = run(CommandSpec::new(sh())
        .args(["-c", "cat; exit 3"])
        .stdin_bytes(b"plan\nsecret\n"))
    .unwrap();
    assert_eq!(out.stdout, b"plan\nsecret\n");
    assert_eq!(out.status.code(), Some(3));
    assert!(!out.success());
    let err =
        run_checked(CommandSpec::new(sh()).args(["-c", "echo boom >&2; exit 4"])).unwrap_err();
    assert!(err.to_string().contains("boom"), "{err}");
}

#[test]
fn timeout_kills_the_program_and_its_descendants() {
    let tmp = sandbox();
    let marker = tmp.path().join("grandchild-alive");
    // Le petit-enfant garde stdout ouvert : sans le kill du groupe, la
    // lecture ne finirait jamais.
    let script = format!("(sleep 3; touch {}) & sleep 60", marker.display());
    let start = Instant::now();
    let err = run(CommandSpec::new(sh())
        .args(["-c", &script])
        .timeout(Some(Duration::from_millis(300))))
    .unwrap_err();
    assert!(matches!(err, PortError::Timeout(_)), "{err:?}");
    assert!(start.elapsed() < Duration::from_secs(10));
    std::thread::sleep(Duration::from_secs(4));
    assert!(!marker.exists(), "descendant survived the timeout");
}

#[test]
fn output_is_capped() {
    let out = run(CommandSpec::new(sh())
        .args(["-c", "head -c 100000 /dev/zero"])
        .max_output(1000))
    .unwrap();
    assert!(out.stdout.len() <= 1000, "{}", out.stdout.len());
    assert!(out.success());
}

#[test]
fn env_clear_hides_the_parent_environment() {
    let out = run(CommandSpec::new(sh())
        .args(["-c", "echo \"[${GLFOS_CC_TEST02_SECRET:-}][${FOO:-}]\""])
        .env_clear()
        .env("FOO", "bar"))
    .unwrap();
    // La variable du parent n'existe pas ici : on la crée juste pour l'enfant
    // suivant, sans toucher à l'environnement du processus de test.
    assert_eq!(out.stdout_text(), "[][bar]\n");
}

#[test]
fn streaming_relays_lines_in_order_without_timeout() {
    let mut lines = Vec::new();
    let status = run_streaming(
        CommandSpec::new(sh())
            .args(["-c", "echo one; echo two >&2; sleep 0.2; echo three"])
            .timeout(None),
        &mut |stream, line| lines.push((stream, line.to_owned())),
    )
    .unwrap();
    assert!(status.success());
    let stdout: Vec<_> = lines
        .iter()
        .filter(|(s, _)| *s == OutputStream::Stdout)
        .map(|(_, l)| l.as_str())
        .collect();
    assert_eq!(stdout, ["one", "three"]);
    assert!(lines.contains(&(OutputStream::Stderr, "two".to_owned())));
}

#[test]
fn streaming_survives_a_closed_output_and_reports_a_signal() {
    let mut lines = Vec::new();
    let status = run_streaming(
        CommandSpec::new(sh()).args(["-c", "echo before; exec >&- 2>&-; sleep 0.2; kill -9 $$"]),
        &mut |_, line| lines.push(line.to_owned()),
    )
    .unwrap();
    assert_eq!(lines, ["before"]);
    assert_eq!(status.code(), None);
    assert_eq!(glfos_system::command::describe_status(&status), "signal 9");
}
