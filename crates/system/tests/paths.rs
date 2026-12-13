//! Bac à sable `GLFOS_CC_ROOT` (spec §8.3) : `paths::prepare_sandbox`.
//! Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{mode, sandbox};
use glfos_core::SystemPaths;
use glfos_system::paths::{prepare_sandbox, SANDBOX_DIRS};

#[test]
fn sandbox_tree_is_created_under_the_root_only() {
    assert!(prepare_sandbox(&SystemPaths::system()).is_err());
    let tmp = sandbox();
    let paths = SystemPaths::under_root(tmp.path());
    prepare_sandbox(&paths).unwrap();
    for dir in SANDBOX_DIRS {
        assert!(paths.resolve(std::path::Path::new(dir)).is_dir(), "{dir}");
    }
    // Idempotent.
    prepare_sandbox(&paths).unwrap();
}

/// La documentation de `prepare_sandbox` annonce `/run/glf-customizer` et
/// l'état du Control Center en `0700` (comme sur le vrai système).
#[test]
#[ignore = "BUG-TEST-02-001"]
fn staging_root_and_state_dir_are_private() {
    let tmp = sandbox();
    let paths = SystemPaths::under_root(tmp.path());
    prepare_sandbox(&paths).unwrap();
    assert_eq!(mode(&paths.staging_root), 0o700);
    assert_eq!(mode(&paths.state_dir), 0o700);
}
