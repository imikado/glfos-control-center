//! Outils partagés des tests boîte noire de `glfos-system` (TEST-02).
#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Racine du dépôt.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Faux programme de `tests/fixtures/bin/`.
pub fn fake(name: &str) -> PathBuf {
    repo_root().join("tests/fixtures/bin").join(name)
}

/// Bac à sable temporaire (supprimé à la fin du test).
pub fn sandbox() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("glfos-cc-test02-")
        .tempdir()
        .expect("temporary directory")
}

/// Copie un faux programme dans `dir` (exécutable) et renvoie son chemin.
pub fn install_fake(dir: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let dst = dir.join(name);
    std::fs::copy(fake(name), &dst).unwrap();
    std::fs::set_permissions(&dst, std::fs::Permissions::from_mode(0o755)).unwrap();
    dst
}

/// Écrit un script exécutable.
pub fn write_script(path: &Path, content: &str) {
    std::fs::write(path, content).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Droits d'un chemin (sans suivre les liens).
pub fn mode(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .unwrap()
        .permissions()
        .mode()
        & 0o7777
}

/// Vrai si les tests tournent en root (certains refus de droits n'existent pas).
pub fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// Noms des entrées d'un dossier, triés.
pub fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
