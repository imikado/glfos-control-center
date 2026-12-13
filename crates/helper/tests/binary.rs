//! Le **binaire** du helper (TEST-02) : reprise après interruption (§5.8,
//! journal de transaction) avec un helper tué par SIGKILL pendant que
//! glf-update tourne, et garde-fous du binaire de production (§8.3).
//!
//! Les tests de reprise demandent le binaire de test :
//! `cargo test -p glfos-control-center-helper --features testing`.
//! Ils ne tournent que dans un bac à sable `GLFOS_CC_ROOT`, jamais avec
//! pkexec, faux glf-update et faux nixos-rebuild seulement.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::io::Write;
#[cfg(feature = "testing")]
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use common::*;
#[cfg(feature = "testing")]
use glfos_core::entity::encode_helper_input;

const HELPER: &str = env!("CARGO_BIN_EXE_glfos-control-center-helper");

fn helper(sb: &Sandbox, args: &[&str]) -> Command {
    let mut cmd = Command::new(HELPER);
    cmd.args(args)
        .env("GLFOS_CC_ROOT", &sb.paths.root)
        .env("GLFOS_CC_GLF_UPDATE", &sb.paths.glf_update)
        .env("GLFOS_CC_NIXOS_REBUILD", sb.bin.join("nixos-rebuild"))
        .env("GLFOS_CC_PREEVAL", "skip")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

/// Lance le helper, envoie `input`, renvoie (code, lignes JSON).
fn run_bin(sb: &Sandbox, args: &[&str], input: &[u8]) -> (i32, Vec<serde_json::Value>) {
    let mut child = helper(sb, args).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    let events = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON Lines"))
        .collect();
    (out.status.code().unwrap_or(-1), events)
}

fn reason(events: &[serde_json::Value]) -> Option<String> {
    let last = events.last()?;
    assert_eq!(last["type"], "result", "{events:#?}");
    last["reason"].as_str().map(str::to_owned)
}

#[test]
fn production_binary_is_not_a_testing_build() {
    let out = Command::new(HELPER).arg("--version").output().unwrap();
    assert!(out.status.success());
    let version = String::from_utf8(out.stdout).unwrap();
    assert!(version.contains("protocol"), "{version}");
    assert_eq!(
        version.contains("TESTING BUILD"),
        cfg!(feature = "testing"),
        "{version}"
    );
}

#[test]
fn usage_errors_exit_64() {
    for args in [
        &[][..],
        &["frobnicate"],
        &["recover"],
        &["apply", "--force"],
    ] {
        let out = Command::new(HELPER).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(64), "{args:?}");
    }
}

/// Sans la feature, `GLFOS_CC_ROOT` est ignoré : rien n'est écrit dans le
/// bac à sable (une entrée invalide, en `--dry-run`, n'atteint jamais le
/// vrai système).
#[cfg(not(feature = "testing"))]
#[test]
fn production_binary_ignores_the_sandbox_variables() {
    let sb = Sandbox::new();
    let before = sb.all_bytes();
    let (code, events) = run_bin(&sb, &["apply", "--dry-run"], b"{ not json");
    assert_ne!(code, 0);
    assert!(reason(&events).is_some());
    assert_eq!(sb.all_bytes(), before);
}

/// Tue (SIGKILL) le helper pendant que glf-update tourne, puis glf-update.
#[cfg(feature = "testing")]
fn interrupted_application(sb: &Sandbox) {
    use std::time::{Duration, Instant};
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=hang");
    let (request, secrets) = sb.default_plan();
    let input = encode_helper_input(&request, &secrets).unwrap();
    let mut child = helper(sb, &["apply"]).process_group(0).spawn().unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    let start = Instant::now();
    let pid = loop {
        let calls = sb.glf_update_calls();
        if let Some(pid) = calls.lines().find_map(|l| l.strip_prefix("pid ")) {
            break pid.trim().parse::<i32>().unwrap();
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "glf-update never started: {calls}"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    child.kill().unwrap();
    child.wait().unwrap();
    let pid = rustix::process::Pid::from_raw(pid).unwrap();
    let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
    // Le verrou est relâché quand le faux glf-update disparaît.
    let start = Instant::now();
    while std::fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero())).is_ok_and(|s| {
        !s.split_whitespace()
            .nth(2)
            .is_some_and(|state| state == "Z")
    }) {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(sb.paths.journal().exists(), "journal kept after the crash");
}

#[cfg(feature = "testing")]
#[test]
fn interrupted_application_blocks_new_ones_until_recovered() {
    let sb = Sandbox::new();
    // Plan préparé sur l'état de départ, avant l'interruption.
    let (request, secrets) = sb.default_plan();
    let input = encode_helper_input(&request, &secrets).unwrap();
    interrupted_application(&sb);
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=0");

    // Nouvelle application refusée tant que le journal est là.
    let (code, events) = run_bin(&sb, &["apply"], &input);
    assert_eq!(code, 8, "{events:#?}");
    assert_eq!(reason(&events).as_deref(), Some("recovery_needed"));

    // Le dry-run de la reprise décrit sans écrire.
    let before = sb.all_bytes();
    let (code, events) = run_bin(&sb, &["recover", "restore", "--dry-run"], b"");
    assert_eq!(code, 0, "{events:#?}");
    assert_eq!(sb.all_bytes(), before);

    // Restauration : fichiers d'avant, journal supprimé.
    let (code, events) = run_bin(&sb, &["recover", "restore"], b"");
    assert_eq!(code, 0, "{events:#?}");
    assert!(!sb.paths.journal().exists());
    assert_eq!(
        sb.read("customConfig/default.nix").as_deref(),
        Some(DEFAULT_NIX)
    );
    assert!(!sb.etc("customConfig/GLF-Apps/demo/demo.nix").exists());

    // glf-update, tué lui aussi, reprend d'abord sa propre transaction :
    // code 76, l'application est à relancer (§5.9), nos fichiers restaurés.
    let (code, events) = run_bin(&sb, &["apply"], &input);
    assert_eq!(code, 6, "{events:#?}");
    assert_eq!(reason(&events).as_deref(), Some("retry_needed"));
    assert!(!sb.paths.journal().exists());
    assert_eq!(
        sb.read("customConfig/default.nix").as_deref(),
        Some(DEFAULT_NIX)
    );

    // Puis l'application passe.
    let (code, events) = run_bin(&sb, &["apply"], &input);
    assert_eq!(code, 0, "{events:#?}");
    assert!(sb
        .read("customConfig/GLF-Apps/demo/demo.nix")
        .unwrap()
        .contains("Hello from TEST-02"));
}

#[cfg(feature = "testing")]
#[test]
fn interrupted_application_can_be_finished() {
    let sb = Sandbox::new();
    interrupted_application(&sb);
    // Le faux glf-update a été tué sans reprise de sa propre transaction :
    // on simule une reprise déjà faite pour ne tester que la nôtre.
    for name in ["flake.nix", "customized.nix", "glf-customizer-state.nix"] {
        let _ = std::fs::remove_file(sb.etc(&format!(".{name}.fake-backup")));
    }
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=0");
    let (code, events) = run_bin(&sb, &["recover", "finish"], b"");
    assert_eq!(code, 0, "{events:#?}");
    assert!(!sb.paths.journal().exists());
    assert!(sb
        .read("customConfig/GLF-Apps/demo/demo.nix")
        .unwrap()
        .contains("Hello from TEST-02"));
    assert!(
        sb.glf_update_calls().ends_with("result 0\n"),
        "{}",
        sb.glf_update_calls()
    );

    // Plus rien à reprendre.
    let (code, events) = run_bin(&sb, &["recover", "finish"], b"");
    assert_eq!(code, 0, "{events:#?}");
}

#[cfg(feature = "testing")]
#[test]
fn testing_binary_applies_in_the_sandbox() {
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    let input = encode_helper_input(&request, &secrets).unwrap();
    let (code, events) = run_bin(&sb, &["apply"], &input);
    assert_eq!(code, 0, "{events:#?}");
    // JSON Lines : chaque ligne a un type, un seul result, en dernier.
    assert!(events.iter().all(|e| e["type"].is_string()));
    assert_eq!(events.iter().filter(|e| e["type"] == "result").count(), 1);
    assert_eq!(events.last().unwrap()["status"], "success");
    let all = String::from_utf8_lossy(
        &sb.all_bytes()
            .into_iter()
            .flat_map(|(_, b)| b)
            .collect::<Vec<u8>>(),
    )
    .into_owned();
    assert!(!all.contains(SECRET_VALUE));
}
