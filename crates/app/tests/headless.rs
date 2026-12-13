#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Ouverture de la fenêtre sans affichage réel (TEST-20, spec §8.2).
//!
//! Le binaire est lancé sous `xvfb-run` avec `G_DEBUG=fatal-warnings` : tout
//! avertissement GTK/GLib fait tomber le processus ou s'écrit sur la sortie
//! d'erreur ; le test échoue dans les deux cas. Sans `xvfb-run` (hors
//! devShell), les tests sont sautés, sauf si `GLFOS_CC_REQUIRE_DISPLAY=1`.

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_glfos-control-center");

/// Temps laissé à la fenêtre pour s'afficher et charger les panneaux.
const SETTLE_SECS: u32 = 4;

fn have(program: &str) -> bool {
    Command::new(program).arg("--help").output().is_ok()
}

fn skip_without_xvfb() -> bool {
    if have("xvfb-run") && have("sh") {
        return false;
    }
    assert!(
        std::env::var_os("GLFOS_CC_REQUIRE_DISPLAY").is_none(),
        "xvfb-run is required (GLFOS_CC_REQUIRE_DISPLAY is set)"
    );
    eprintln!("SKIPPED: xvfb-run not found (run inside `nix develop`)");
    true
}

/// Lance l'application sous Xvfb, la laisse vivre `SETTLE_SECS` secondes,
/// vérifie qu'elle tourne encore (`ALIVE`), puis l'arrête.
fn run_app(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let script = format!(
        "\"$0\" \"$@\" & pid=$!; sleep {SETTLE_SECS}; \
         if kill -0 $pid 2>/dev/null; then echo ALIVE; kill $pid; wait $pid 2>/dev/null; \
         else wait $pid; echo \"EXITED $?\"; fi"
    );
    let home = std::env::temp_dir().join(format!("glfos-cc-test20-home-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    let mut cmd = Command::new("xvfb-run");
    cmd.args([
        "-a",
        "--server-args=-screen 0 1280x800x24",
        "sh",
        "-c",
        &script,
        BIN,
    ])
    .args(args)
    .env_remove("WAYLAND_DISPLAY")
    .env("GDK_BACKEND", "x11")
    .env("G_DEBUG", "fatal-warnings")
    .env("GTK_A11Y", "none")
    .env("NO_AT_BRIDGE", "1")
    .env("HOME", &home)
    .env("XDG_CONFIG_HOME", home.join("config"))
    .env("XDG_DATA_HOME", home.join("data"))
    .env("XDG_CACHE_HOME", home.join("cache"));
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("xvfb-run");
    let _ = std::fs::remove_dir_all(&home);
    out
}

fn assert_healthy(what: &str, out: &Output) {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stdout.contains("ALIVE"),
        "{what}: the application did not stay open\nstdout: {stdout}\nstderr: {stderr}"
    );
    for bad in ["WARNING", "CRITICAL", "panicked", "Gtk-Warning", "GLib-"] {
        assert!(
            !stderr.contains(bad),
            "{what}: unexpected `{bad}` on stderr\n{stderr}"
        );
    }
}

#[test]
fn every_registered_panel_opens_in_demo_without_warning() {
    if skip_without_xvfb() {
        return;
    }
    let ids: Vec<String> = glfos_registry::descriptors()
        .iter()
        .map(|d| d.id.to_string())
        .collect();
    assert!(!ids.is_empty());
    for id in ids {
        let out = run_app(&["--demo", "--panel", &id], &[]);
        assert_healthy(&format!("panel {id}"), &out);
    }
}

#[test]
fn window_opens_without_panel_argument() {
    if skip_without_xvfb() {
        return;
    }
    assert_healthy("no --panel", &run_app(&["--demo"], &[]));
}

#[test]
fn every_demo_scenario_opens_without_warning() {
    if skip_without_xvfb() {
        return;
    }
    // Chaque scénario du mode démonstration (hors ligne, glf-update en cours,
    // application impossible, dernier échec…).
    for scenario in [
        "update-running",
        "update-failed",
        "update-soon",
        "offline",
        "low-space",
        "no-helper",
        "last-apply-failed",
        "warning",
    ] {
        let out = run_app(&["--demo"], &[("GLFOS_CC_DEMO", scenario)]);
        assert_healthy(&format!("scenario {scenario}"), &out);
    }
}

#[test]
fn unknown_panel_does_not_crash() {
    if skip_without_xvfb() {
        return;
    }
    assert_healthy(
        "unknown --panel",
        &run_app(&["--demo", "--panel", "does-not-exist"], &[]),
    );
}

#[test]
fn command_line_errors_use_exit_code_64() {
    let out = Command::new(BIN).arg("--bogus").output().unwrap();
    assert_eq!(out.status.code(), Some(64));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Usage"));
    let out = Command::new(BIN).arg("--version").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("glfos-control-center"));
}
