//! `RootSystem` offert aux actions des panneaux par le helper (§4.3, §5.2,
//! §8.1) : chemins absolus sans `..`, jamais sous `/etc/nixos`, aucun lien
//! suivi, programmes par chemin absolu, dry-run sans effet. TEST-02.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::ffi::OsString;
use std::path::Path;

use common::*;
use glfos_helper::root::ActionRoot;
use glfos_panel_api::{ActionError, RootSystem, VecEventSink};

const TARGET: &str = "/var/lib/glfos-control-center/test02/file";

#[test]
fn paths_must_be_absolute_without_dotdot_and_outside_etc_nixos() {
    let sb = Sandbox::new();
    let ctx = sb.ctx();
    let sys = ActionRoot::new(&ctx, false);
    for bad in [
        "relative/file",
        "/var/lib/../../etc/shadow",
        "/etc/nixos/configuration.nix",
        "/etc/nixos/customConfig/default.nix",
    ] {
        let p = Path::new(bad);
        assert!(
            matches!(
                sys.write_file(p, b"x", 0o600, None),
                Err(ActionError::Refused(_))
            ),
            "{bad}"
        );
        assert!(sys.remove_file(p).is_err(), "{bad}");
        assert!(sys.create_dir_all(p, 0o700).is_err(), "{bad}");
    }
    assert_eq!(sb.read("configuration.nix").as_deref(), Some(CONFIGURATION));
}

#[test]
fn write_read_remove_and_create_in_the_sandbox() {
    let sb = Sandbox::new();
    let ctx = sb.ctx();
    let sys = ActionRoot::new(&ctx, false);
    assert!(!sys.dry_run());
    let target = Path::new(TARGET);
    let real = sys.resolve(target);
    assert!(real.starts_with(&sb.paths.root));
    assert_eq!(sys.read_file(target).unwrap(), None);
    sys.create_dir_all(target.parent().unwrap(), 0o700).unwrap();
    assert_eq!(mode(real.parent().unwrap()), 0o700);
    // Propriétaire : le nôtre (chown vers soi-même permis sans root).
    let me = (
        rustix::process::getuid().as_raw(),
        rustix::process::getgid().as_raw(),
    );
    sys.write_file(target, b"secret-free\n", 0o640, Some(me))
        .unwrap();
    assert_eq!(mode(&real), 0o640);
    assert_eq!(
        sys.read_file(target).unwrap().as_deref(),
        Some(&b"secret-free\n"[..])
    );
    sys.remove_file(target).unwrap();
    sys.remove_file(target).unwrap(); // idempotent
    assert!(!real.exists());
}

#[test]
fn symlinks_are_never_followed() {
    let sb = Sandbox::new();
    let ctx = sb.ctx();
    let sys = ActionRoot::new(&ctx, false);
    let outside = sb.tmp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let dir = sys.resolve(Path::new("/var/lib/glfos-control-center"));
    std::fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("test02")).unwrap();
    assert!(sys
        .write_file(Path::new(TARGET), b"x", 0o600, None)
        .is_err());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);

    // Lien final vers un fichier : remplacé ou refusé, jamais suivi.
    std::fs::remove_file(dir.join("test02")).unwrap();
    std::fs::create_dir_all(dir.join("test02")).unwrap();
    let victim = outside.join("victim");
    std::fs::write(&victim, "keep").unwrap();
    std::os::unix::fs::symlink(&victim, dir.join("test02/file")).unwrap();
    let _ = sys.write_file(Path::new(TARGET), b"x", 0o600, None);
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
}

#[test]
fn dry_run_describes_without_effect() {
    let sb = Sandbox::new();
    let ctx = sb.ctx();
    let sys = ActionRoot::new(&ctx, true);
    assert!(sys.dry_run());
    let before = sb.all_bytes();
    let target = Path::new(TARGET);
    sys.create_dir_all(target.parent().unwrap(), 0o700).unwrap();
    sys.write_file(target, b"abc", 0o600, None).unwrap();
    sys.remove_file(target).unwrap();
    let out = sys
        .run(
            &sb.bin.join("nixos-rebuild"),
            &[OsString::from("switch")],
            Some(b"never sent"),
        )
        .unwrap();
    assert!(out.success());
    assert_eq!(sb.all_bytes(), before);
    assert_eq!(sb.nixos_rebuild_calls(), "");
    let mut sink = VecEventSink::default();
    sys.flush(&mut sink);
    let text = format!("{:?}", sink.events);
    for word in ["would create", "would write", "would delete", "would run"] {
        assert!(text.contains(word), "{word}: {text}");
    }
    assert!(!text.contains("never sent"));
}

#[test]
fn programs_run_by_absolute_path_only() {
    let sb = Sandbox::new();
    let ctx = sb.ctx();
    let sys = ActionRoot::new(&ctx, false);
    assert!(matches!(
        sys.run(Path::new("nixos-rebuild"), &[], None),
        Err(ActionError::Refused(_))
    ));
    let err = sys
        .run(Path::new("/nonexistent/glfos-cc/prog"), &[], None)
        .unwrap_err();
    assert!(matches!(err, ActionError::Command { .. }), "{err:?}");

    // Programme réel, stdin transmis, code de sortie rapporté.
    let script = sb.tmp.path().join("cat-and-fail");
    let sh = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|d| d.join("sh"))
        .find(|p| p.is_file())
        .unwrap();
    write_exec(
        &script,
        format!("#!{}\ncat; echo \"args:$*\" >&2; exit 3\n", sh.display()).as_bytes(),
    );
    let out = sys
        .run(&script, &[OsString::from("a b")], Some(b"from-stdin"))
        .unwrap();
    assert_eq!(out.status, Some(3));
    assert!(!out.success());
    // Le hôte peut terminer l'entrée par une fin de ligne.
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim_end(),
        "from-stdin"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("args:a b"));
}
