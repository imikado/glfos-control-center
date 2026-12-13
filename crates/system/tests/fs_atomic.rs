//! Écriture atomique de `LocalFileSystem` (spec §8.1) : fichier temporaire
//! dans le même dossier, `fsync`, `rename`, `fsync` du dossier, droits
//! explicites. Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{entries, is_root, mode, sandbox};
use glfos_core::contract::{FileKind, FileSystem};
use glfos_system::fs::LocalFileSystem;

#[test]
fn new_file_has_exact_content_and_mode_and_no_temporary_left() {
    let tmp = sandbox();
    let fs = LocalFileSystem::strict();
    for (name, wanted) in [("a.nix", 0o444), ("b.json", 0o600), ("c", 0o644)] {
        let path = tmp.path().join(name);
        fs.write_atomic(&path, b"{ }\n", wanted).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"{ }\n");
        assert_eq!(mode(&path), wanted, "{name}");
    }
    assert_eq!(entries(tmp.path()), ["a.nix", "b.json", "c"]);
}

#[test]
fn overwrite_replaces_content_and_mode() {
    let tmp = sandbox();
    let fs = LocalFileSystem::strict();
    let path = tmp.path().join("f.nix");
    fs.write_atomic(&path, b"old", 0o644).unwrap();
    fs.write_atomic(&path, b"new content", 0o444).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"new content");
    assert_eq!(mode(&path), 0o444);
    // Écrire par-dessus un fichier en lecture seule (cas de GLF-Apps/) passe
    // par un renommage : le dossier doit être inscriptible, pas le fichier.
    fs.write_atomic(&path, b"again", 0o444).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"again");
    assert_eq!(entries(tmp.path()), ["f.nix"]);
}

#[test]
fn empty_and_large_contents() {
    let tmp = sandbox();
    let fs = LocalFileSystem::strict();
    let path = tmp.path().join("f");
    fs.write_atomic(&path, b"", 0o644).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"");
    let big: Vec<u8> = (0..4 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    fs.write_atomic(&path, &big, 0o644).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), big);
}

#[test]
fn missing_parent_is_an_error_and_creates_nothing() {
    let tmp = sandbox();
    let fs = LocalFileSystem::strict();
    let path = tmp.path().join("missing/f.nix");
    assert!(fs.write_atomic(&path, b"x", 0o644).is_err());
    assert!(entries(tmp.path()).is_empty());
}

#[test]
fn failed_write_keeps_the_old_file_and_leaves_no_temporary() {
    if is_root() {
        eprintln!("ignoré en root : un dossier 0555 reste inscriptible");
        return;
    }
    let tmp = sandbox();
    let fs = LocalFileSystem::strict();
    let dir = tmp.path().join("ro");
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("f.nix");
    fs.write_atomic(&path, b"old", 0o644).unwrap();
    std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
    let result = fs.write_atomic(&path, b"new", 0o644);
    std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert!(result.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert_eq!(entries(&dir), ["f.nix"]);
}

#[test]
fn destination_that_is_a_directory_is_refused() {
    let tmp = sandbox();
    let fs = LocalFileSystem::strict();
    let path = tmp.path().join("d");
    std::fs::create_dir(&path).unwrap();
    assert!(fs.write_atomic(&path, b"x", 0o644).is_err());
    assert!(path.is_dir());
}

#[test]
fn create_dir_all_sets_exact_modes() {
    let tmp = sandbox();
    let fs = LocalFileSystem::strict();
    let deep = tmp.path().join("a/b/c");
    // 0o750 : en non-root, un parent en 0555 interdirait de créer la suite
    // (le helper, root, crée GLF-Apps/ en 0555).
    fs.create_dir_all(&deep, 0o750).unwrap();
    for d in ["a", "a/b", "a/b/c"] {
        assert_eq!(mode(&tmp.path().join(d)), 0o750, "{d}");
    }
    // Déjà présent : pas d'erreur, droits existants gardés.
    fs.create_dir_all(&deep, 0o700).unwrap();
    assert_eq!(mode(&deep), 0o750);
    for d in ["a/b/c", "a/b", "a"] {
        std::fs::set_permissions(
            tmp.path().join(d),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
    }
}

#[test]
fn remove_file_is_idempotent() {
    let tmp = sandbox();
    let fs = LocalFileSystem::strict();
    let path = tmp.path().join("f");
    std::fs::write(&path, "x").unwrap();
    fs.remove_file(&path).unwrap();
    assert!(!path.exists());
    fs.remove_file(&path).unwrap();
}

#[test]
fn metadata_and_read_of_missing_file() {
    let tmp = sandbox();
    let fs = LocalFileSystem::strict();
    let path = tmp.path().join("absent");
    assert_eq!(fs.read(&path).unwrap(), None);
    assert_eq!(fs.metadata(&path).unwrap(), None);
    std::fs::write(&path, "abc").unwrap();
    let info = fs.metadata(&path).unwrap().unwrap();
    assert_eq!(info.kind, FileKind::File);
    assert_eq!(info.len, 3);
}

// --- Interruption simulée ------------------------------------------------
//
// Un processus enfant (ce même binaire de test) réécrit sans arrêt un fichier
// avec deux contenus de 1 Mio alternés ; il est tué par SIGKILL à des instants
// variés. Après chaque coupure, le fichier contient exactement l'un des deux
// contenus : jamais un mélange, jamais un fichier tronqué ou vide.

const CHILD_ENV: &str = "GLFOS_CC_TEST02_ATOMIC_CHILD";
const SIZE: usize = 1024 * 1024;

fn content(byte: u8) -> Vec<u8> {
    vec![byte; SIZE]
}

/// Point d'entrée de l'enfant : ne fait rien hors de ce rôle.
#[test]
fn atomic_writer_child() {
    let Some(target) = std::env::var_os(CHILD_ENV) else {
        return;
    };
    let fs = LocalFileSystem::strict();
    let target = Path::new(&target);
    let (a, b) = (content(b'a'), content(b'b'));
    std::fs::write(target.with_extension("ready"), "").unwrap();
    loop {
        fs.write_atomic(target, &a, 0o644).unwrap();
        fs.write_atomic(target, &b, 0o644).unwrap();
    }
}

#[test]
fn interrupted_write_never_leaves_a_partial_file() {
    let tmp = sandbox();
    let target = tmp.path().join("settings.json");
    std::fs::write(&target, content(b'a')).unwrap();
    let exe = std::env::current_exe().unwrap();
    for round in 0..12u64 {
        let ready = target.with_extension("ready");
        let _ = std::fs::remove_file(&ready);
        let mut child = Command::new(&exe)
            .args([
                "atomic_writer_child",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, &target)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !ready.exists() {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "child not started"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(3 + round * 7));
        child.kill().unwrap();
        child.wait().unwrap();
        let got = std::fs::read(&target).unwrap();
        assert_eq!(got.len(), SIZE, "round {round}: truncated file");
        assert!(
            got == content(b'a') || got == content(b'b'),
            "round {round}: mixed content"
        );
        // Le fichier temporaire éventuel est caché (nom en « . ») et ne
        // remplace jamais la destination.
        for name in entries(tmp.path()) {
            assert!(
                name == "settings.json" || name == "settings.ready" || name.starts_with('.'),
                "unexpected file {name}"
            );
        }
    }
}
