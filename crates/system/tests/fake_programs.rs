//! Vérification des faux programmes de `tests/fixtures/bin/` (TEST-02) :
//! ils reproduisent les codes et les contrôles de glf-update 1.5.0, et
//! n'écrivent que dans le bac à sable.

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use common::{install_fake, sandbox};
use glfos_core::SystemPaths;

/// Cas de dossier préparé invalide : description, fabrique.
type Case<'a> = (&'a str, Box<dyn Fn() -> PathBuf + 'a>);

struct Box_ {
    _tmp: tempfile::TempDir,
    paths: SystemPaths,
    bin: PathBuf,
}

impl Box_ {
    fn new() -> Box_ {
        let tmp = sandbox();
        let paths = SystemPaths::under_root(tmp.path());
        glfos_system::paths::prepare_sandbox(&paths).unwrap();
        let bin = tmp.path().join("bin");
        for name in [
            "glf-update",
            "pkexec",
            "nixos-rebuild",
            "mkfs.ext4",
            "sgdisk",
            "systemctl",
            "lsblk",
            "smbclient",
        ] {
            install_fake(&bin, name);
        }
        std::fs::write(paths.etc_nixos.join("customized.nix"), "old customized\n").unwrap();
        std::fs::write(
            paths.etc_nixos.join("glf-customizer-state.nix"),
            "old state\n",
        )
        .unwrap();
        Box_ {
            _tmp: tmp,
            paths,
            bin,
        }
    }

    /// Dossier préparé valide : `run/glf-customizer/apply-<n>` (0700).
    fn stage(&self, n: u32) -> PathBuf {
        let dir = self.paths.staging_root.join(format!("apply-{n}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(dir.join("customized.nix"), "new customized\n").unwrap();
        std::fs::write(dir.join("glf-customizer-state.nix"), "new state\n").unwrap();
        dir
    }

    fn glf_update(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut cmd = Command::new(self.bin.join("glf-update"));
        cmd.args(args)
            .env("GLFOS_CC_ROOT", &self.paths.root)
            .stdin(Stdio::null());
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    }

    fn apply(&self, dir: &Path, env: &[(&str, &str)]) -> Output {
        self.glf_update(&["--apply-config", "--staged", dir.to_str().unwrap()], env)
    }

    fn etc(&self, name: &str) -> String {
        std::fs::read_to_string(self.paths.etc_nixos.join(name)).unwrap()
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.paths.root.join("fake-glf-update.calls")).unwrap_or_default()
    }
}

#[test]
fn capabilities_without_sandbox() {
    let out = Command::new(common::fake("glf-update"))
        .arg("--capabilities")
        .env_remove("GLFOS_CC_ROOT")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "apply-config=1\n");
}

#[test]
fn success_installs_staged_files_in_0644() {
    let b = Box_::new();
    let dir = b.stage(1);
    let out = b.apply(&dir, &[]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(b.etc("customized.nix"), "new customized\n");
    assert_eq!(b.etc("glf-customizer-state.nix"), "new state\n");
    assert_eq!(
        common::mode(&b.paths.etc_nixos.join("customized.nix")),
        0o644
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("building the system configuration"));
    assert!(b.calls().contains("switch=0"));
    assert!(std::fs::read_to_string(&b.paths.glf_update_status)
        .unwrap()
        .starts_with("ok|"));
    // Comme le vrai, le dossier préparé reste (le helper le supprime).
    assert!(dir.exists());
    let out = b.apply(&b.stage(2), &[]);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn switch_flag_is_recorded() {
    let b = Box_::new();
    let dir = b.stage(1);
    let out = b.glf_update(
        &[
            "--apply-config",
            "--staged",
            dir.to_str().unwrap(),
            "--switch",
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(b.calls().contains("switch=1"));
}

#[test]
fn failure_restores_its_own_files() {
    let b = Box_::new();
    for code in ["1", "3"] {
        let out = b.apply(&b.stage(1), &[("FAKE_GLF_UPDATE_CODE", code)]);
        assert_eq!(out.status.code(), Some(code.parse().unwrap()));
        assert_eq!(b.etc("customized.nix"), "old customized\n");
        assert_eq!(b.etc("glf-customizer-state.nix"), "old state\n");
        assert!(std::fs::read_to_string(&b.paths.glf_update_status)
            .unwrap()
            .starts_with("failed|"));
    }
}

#[test]
fn invalid_staged_directories_give_code_2_before_the_lock() {
    let b = Box_::new();
    // Verrou tenu : le refus du dossier (2) passe avant le verrou (75).
    let lock = std::fs::File::create(&b.paths.glf_update_lock).unwrap();
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive).unwrap();

    let ok = b.stage(1);
    let cases: Vec<Case> = vec![
        (
            "extra file",
            Box::new(|| {
                let d = b.stage(2);
                std::fs::write(d.join("configuration.nix"), "{}").unwrap();
                d
            }),
        ),
        (
            "missing state",
            Box::new(|| {
                let d = b.stage(3);
                std::fs::remove_file(d.join("glf-customizer-state.nix")).unwrap();
                d
            }),
        ),
        (
            "mode 0755",
            Box::new(|| {
                let d = b.stage(4);
                std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
                d
            }),
        ),
        (
            "symlinked file",
            Box::new(|| {
                let d = b.stage(5);
                std::fs::remove_file(d.join("customized.nix")).unwrap();
                symlink("/etc/hostname", d.join("customized.nix")).unwrap();
                d
            }),
        ),
        (
            "not a direct child",
            Box::new(|| {
                let d = b.stage(6).join("sub");
                std::fs::create_dir(&d).unwrap();
                d
            }),
        ),
        (
            "outside the root",
            Box::new(|| b.paths.root.join("elsewhere")),
        ),
        (
            "symlinked directory",
            Box::new(|| {
                let d = b.paths.staging_root.join("apply-link");
                symlink(&ok, &d).unwrap();
                d
            }),
        ),
    ];
    for (what, make) in cases {
        let dir = make();
        let out = b.apply(&dir, &[]);
        assert_eq!(out.status.code(), Some(2), "{what}");
    }
    // Racine inscriptible par le groupe : refus.
    std::fs::set_permissions(
        &b.paths.staging_root,
        std::fs::Permissions::from_mode(0o775),
    )
    .unwrap();
    assert_eq!(
        b.apply(&ok, &[]).status.code(),
        Some(2),
        "group-writable root"
    );
    std::fs::set_permissions(
        &b.paths.staging_root,
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    // Dossier valide, verrou tenu : 75, rien n'est installé.
    assert_eq!(b.apply(&ok, &[]).status.code(), Some(75));
    assert_eq!(b.etc("customized.nix"), "old customized\n");
    drop(lock);
}

#[test]
fn usage_errors_give_code_2() {
    let b = Box_::new();
    assert_eq!(
        b.glf_update(&["--apply-config"], &[]).status.code(),
        Some(2)
    );
    assert_eq!(
        b.glf_update(&["--staged", "/x"], &[]).status.code(),
        Some(2)
    );
    assert_eq!(b.glf_update(&["--bogus"], &[]).status.code(), Some(2));
}

#[test]
fn codes_file_is_consumed_one_line_per_call() {
    let b = Box_::new();
    let codes = b.paths.root.join("codes");
    std::fs::write(&codes, "75\n0\n").unwrap();
    let env = [("FAKE_GLF_UPDATE_CODES_FILE", codes.to_str().unwrap())];
    assert_eq!(b.apply(&b.stage(1), &env).status.code(), Some(75));
    assert_eq!(b.etc("customized.nix"), "old customized\n");
    assert_eq!(b.apply(&b.stage(1), &env).status.code(), Some(0));
    assert_eq!(b.etc("customized.nix"), "new customized\n");
    assert_eq!(b.apply(&b.stage(1), &env).status.code(), Some(0));
}

#[test]
fn crash_then_next_call_recovers_with_76() {
    let b = Box_::new();
    let out = b.apply(&b.stage(1), &[("FAKE_GLF_UPDATE_CODE", "crash")]);
    assert_eq!(out.status.code(), None, "killed by a signal");
    assert_eq!(b.etc("customized.nix"), "new customized\n");
    let dir = b.stage(2);
    let out = b.apply(&dir, &[]);
    assert_eq!(out.status.code(), Some(76));
    assert_eq!(b.etc("customized.nix"), "old customized\n");
    assert!(!dir.exists(), "76 discards the staged directory");
    assert_eq!(b.apply(&b.stage(3), &[]).status.code(), Some(0));
}

#[test]
fn code_76_discards_the_staged_directory() {
    let b = Box_::new();
    let dir = b.stage(1);
    assert_eq!(
        b.apply(&dir, &[("FAKE_GLF_UPDATE_CODE", "76")])
            .status
            .code(),
        Some(76)
    );
    assert!(!dir.exists());
    assert_eq!(b.etc("customized.nix"), "old customized\n");
}

#[test]
fn cut_output_still_succeeds() {
    let b = Box_::new();
    let out = b.apply(&b.stage(1), &[("FAKE_GLF_UPDATE_CODE", "cut")]);
    assert_eq!(out.status.code(), Some(0));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("Done"));
}

#[test]
fn configuration_file_next_to_the_script_is_read() {
    let b = Box_::new();
    std::fs::write(
        b.bin.join("fake-glf-update.env"),
        format!(
            "GLFOS_CC_ROOT={}\nFAKE_GLF_UPDATE_CODE=1\n",
            b.paths.root.display()
        ),
    )
    .unwrap();
    let dir = b.stage(1);
    let out = Command::new(b.bin.join("glf-update"))
        .args(["--apply-config", "--staged", dir.to_str().unwrap()])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn pkexec_runs_absolute_programs_or_returns_126_127() {
    let b = Box_::new();
    let pkexec = b.bin.join("pkexec");
    let glf = b.bin.join("glf-update");
    let out = Command::new(&pkexec)
        .arg(&glf)
        .arg("--capabilities")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let out = Command::new(&pkexec)
        .args(["--disable-internal-agent"])
        .arg(&glf)
        .arg("--capabilities")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        Command::new(&pkexec)
            .arg("glf-update")
            .status()
            .unwrap()
            .code(),
        Some(127)
    );
    for code in ["126", "127"] {
        let out = Command::new(&pkexec)
            .arg(&glf)
            .arg("--capabilities")
            .env("FAKE_PKEXEC_CODE", code)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code.parse().unwrap()));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn nixos_rebuild_and_disk_tools_only_record_their_arguments() {
    let b = Box_::new();
    let run = |name: &str, args: &[&str], env: &[(&str, &str)]| {
        let mut cmd = Command::new(b.bin.join(name));
        cmd.args(args).env("GLFOS_CC_ROOT", &b.paths.root);
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    };
    let out = run(
        "nixos-rebuild",
        &["switch", "--flake", "/etc/nixos#GLF-OS"],
        &[],
    );
    assert_eq!(out.status.code(), Some(0));
    let out = run(
        "nixos-rebuild",
        &["boot"],
        &[("FAKE_NIXOS_REBUILD_CODE", "1")],
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(run("nixos-rebuild", &["bogus"], &[]).status.code(), Some(1));
    let calls = std::fs::read_to_string(b.paths.root.join("fake-nixos-rebuild.calls")).unwrap();
    assert!(calls.starts_with("switch --flake /etc/nixos#GLF-OS\n"));

    for name in ["mkfs.ext4", "sgdisk"] {
        let out = run(name, &["/dev/sdz"], &[]);
        assert_eq!(out.status.code(), Some(0));
        let calls =
            std::fs::read_to_string(b.paths.root.join(format!("fake-{name}.calls"))).unwrap();
        assert_eq!(calls, "/dev/sdz\n");
    }
    let json = b.paths.root.join("lsblk.json");
    std::fs::write(&json, "{\"blockdevices\":[]}").unwrap();
    let out = run(
        "lsblk",
        &["--json"],
        &[("FAKE_LSBLK_OUTPUT", json.to_str().unwrap())],
    );
    assert_eq!(out.stdout, b"{\"blockdevices\":[]}");
    let out = run(
        "smbclient",
        &["-L", "nas.example"],
        &[("FAKE_SMBCLIENT_CODE", "1")],
    );
    assert_eq!(out.status.code(), Some(1));
    let out = run("systemctl", &["is-active", "x"], &[]);
    assert_eq!(out.status.code(), Some(0));
}
