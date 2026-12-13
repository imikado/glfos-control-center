//! Refus des liens symboliques par `LocalFileSystem` (spec §8.1) : aucun
//! lien suivi lors des écritures, chemins parcourus composant par composant
//! (`openat` + `O_NOFOLLOW`), `..` et chemins relatifs refusés.
//! Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{entries, sandbox};
use glfos_core::contract::{FileKind, FileSystem, PortError};
use glfos_system::fs::{copy_tree, LocalFileSystem, SYMLINK_REFUSED};

fn is_symlink_refusal(err: &PortError) -> bool {
    err.to_string().contains(SYMLINK_REFUSED)
}

/// `<tmp>/real/` (dossier avec `f.nix`), `<tmp>/outside/` (cible d'un
/// attaquant, avec `secret`), `<tmp>/link` → `outside`.
fn layout() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = sandbox();
    let real = tmp.path().join("real");
    let outside = tmp.path().join("outside");
    std::fs::create_dir(&real).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(real.join("f.nix"), "real").unwrap();
    std::fs::write(outside.join("secret"), "do not touch").unwrap();
    symlink(&outside, tmp.path().join("link")).unwrap();
    (tmp, real, outside)
}

#[test]
fn write_through_a_symlinked_parent_is_refused() {
    let (tmp, _real, outside) = layout();
    let fs = LocalFileSystem::strict();
    for policy_fs in [LocalFileSystem::strict(), LocalFileSystem::for_user()] {
        let err = policy_fs
            .write_atomic(&tmp.path().join("link/new.nix"), b"x", 0o644)
            .unwrap_err();
        assert!(is_symlink_refusal(&err), "{err}");
        let err = policy_fs
            .write_atomic(&tmp.path().join("link/secret"), b"x", 0o644)
            .unwrap_err();
        assert!(is_symlink_refusal(&err), "{err}");
    }
    assert_eq!(entries(&outside), ["secret"]);
    assert_eq!(
        std::fs::read_to_string(outside.join("secret")).unwrap(),
        "do not touch"
    );
    // Le lien lui-même n'a pas été remplacé.
    let info = fs.metadata(&tmp.path().join("link")).unwrap().unwrap();
    assert_eq!(info.kind, FileKind::Symlink);
}

#[test]
fn write_to_a_symlinked_file_is_refused_and_target_untouched() {
    let (tmp, real, outside) = layout();
    let link = real.join("settings.json");
    symlink(outside.join("secret"), &link).unwrap();
    for fs in [LocalFileSystem::strict(), LocalFileSystem::for_user()] {
        let err = fs.write_atomic(&link, b"pwned", 0o644).unwrap_err();
        assert!(is_symlink_refusal(&err), "{err}");
    }
    assert_eq!(
        std::fs::read_to_string(outside.join("secret")).unwrap(),
        "do not touch"
    );
    assert!(std::fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    let _ = tmp;
}

#[test]
fn dangling_symlink_destination_is_refused() {
    let (tmp, real, _outside) = layout();
    let link = real.join("new.nix");
    symlink(tmp.path().join("nowhere"), &link).unwrap();
    let err = LocalFileSystem::strict()
        .write_atomic(&link, b"x", 0o644)
        .unwrap_err();
    assert!(is_symlink_refusal(&err), "{err}");
    assert!(!tmp.path().join("nowhere").exists());
}

#[test]
fn strict_reads_refuse_symlinks_user_reads_follow_them() {
    let (tmp, real, outside) = layout();
    let link = real.join("linked.nix");
    symlink(outside.join("secret"), &link).unwrap();
    let strict = LocalFileSystem::strict();
    assert!(strict.read(&link).is_err());
    assert!(strict.read(&tmp.path().join("link/secret")).is_err());
    assert!(strict.list_dir(&tmp.path().join("link")).is_err());
    // L'erreur n'est jamais confondue avec « absent » (§4.3).
    assert!(!matches!(strict.read(&link), Ok(None)));

    let user = LocalFileSystem::for_user();
    assert_eq!(user.read(&link).unwrap().unwrap(), b"do not touch");
    assert_eq!(
        user.read(&tmp.path().join("link/secret")).unwrap().unwrap(),
        b"do not touch"
    );
    assert_eq!(user.list_dir(&tmp.path().join("link")).unwrap(), ["secret"]);
}

#[test]
fn metadata_never_follows_a_symlink() {
    let (_tmp, real, outside) = layout();
    let link = real.join("l");
    symlink(outside.join("secret"), &link).unwrap();
    let info = LocalFileSystem::strict().metadata(&link).unwrap().unwrap();
    assert_eq!(info.kind, FileKind::Symlink);
}

#[test]
fn parent_dir_components_and_relative_paths_are_refused() {
    let (tmp, real, _outside) = layout();
    let fs = LocalFileSystem::strict();
    let dotdot = real.join("../outside/secret");
    assert!(fs.read(&dotdot).is_err());
    assert!(fs.write_atomic(&dotdot, b"x", 0o644).is_err());
    assert!(fs.remove_file(&dotdot).is_err());
    assert!(fs.create_dir_all(&real.join("../x"), 0o755).is_err());
    let relative = Path::new("relative/file.nix");
    assert!(fs.read(relative).is_err());
    assert!(fs.write_atomic(relative, b"x", 0o644).is_err());
    assert!(fs.metadata(relative).is_err());
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("outside/secret")).unwrap(),
        "do not touch"
    );
    assert!(!tmp.path().join("x").exists());
}

#[test]
fn create_dir_all_refuses_a_symlinked_component() {
    let (tmp, _real, outside) = layout();
    let fs = LocalFileSystem::strict();
    let err = fs
        .create_dir_all(&tmp.path().join("link/GLF-Apps/firewall"), 0o555)
        .unwrap_err();
    assert!(is_symlink_refusal(&err), "{err}");
    assert_eq!(entries(&outside), ["secret"]);
}

#[test]
fn remove_file_through_a_symlinked_parent_is_refused() {
    let (tmp, _real, outside) = layout();
    let fs = LocalFileSystem::strict();
    assert!(fs.remove_file(&tmp.path().join("link/secret")).is_err());
    assert!(outside.join("secret").exists());
}

#[test]
fn remove_file_on_a_symlink_removes_the_link_only() {
    let (_tmp, real, outside) = layout();
    let link = real.join("l");
    symlink(outside.join("secret"), &link).unwrap();
    LocalFileSystem::strict().remove_file(&link).unwrap();
    assert!(std::fs::symlink_metadata(&link).is_err());
    assert!(outside.join("secret").exists());
}

#[test]
fn reading_a_fifo_never_blocks() {
    let tmp = sandbox();
    let fifo = tmp.path().join("fifo");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &fifo,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o600),
        0,
    )
    .unwrap();
    let start = Instant::now();
    for fs in [LocalFileSystem::strict(), LocalFileSystem::for_user()] {
        assert!(fs.read(&fifo).is_err());
    }
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn copy_tree_recreates_links_without_following_them() {
    let (tmp, real, outside) = layout();
    symlink(outside.join("secret"), real.join("escape")).unwrap();
    std::fs::create_dir(real.join(".git")).unwrap();
    std::fs::write(real.join(".git/HEAD"), "x").unwrap();
    let dst = tmp.path().join("copy");
    let stats = copy_tree(&real, &dst, &|rel| rel == Path::new(".git")).unwrap();
    assert_eq!(stats.files, 1);
    assert_eq!(stats.symlinks, 1);
    assert_eq!(entries(&dst), ["escape", "f.nix"]);
    assert!(std::fs::symlink_metadata(dst.join("escape"))
        .unwrap()
        .file_type()
        .is_symlink());
    // Source par un lien : refusée.
    assert!(
        copy_tree(&tmp.path().join("link"), &tmp.path().join("copy2"), &|_| {
            false
        })
        .is_err()
    );
    // Destination existante : refusée.
    assert!(copy_tree(&real, &dst, &|_| false).is_err());
}
