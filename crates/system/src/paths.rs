//! Chemins système (spec §8.3) : [`SystemPaths`] lu dans l'environnement du
//! processus, et préparation d'un bac à sable `GLFOS_CC_ROOT`.
//!
//! La structure elle-même et sa logique pure sont dans `glfos-core`
//! ([`SystemPaths::from_env`]) ; ce module fait la lecture réelle des
//! variables d'environnement, qui est une E/S.

use std::path::Path;

use glfos_core::contract::{FileSystem, PortError};
use glfos_core::SystemPaths;

use crate::fs::LocalFileSystem;

/// Chemins de l'**interface** : surcharges `GLFOS_CC_*` du processus
/// acceptées (`GLFOS_CC_ROOT`, `GLFOS_CC_GLF_UPDATE`, `GLFOS_CC_PKEXEC`,
/// `GLFOS_CC_HELPER`).
pub fn from_process_env() -> SystemPaths {
    SystemPaths::from_env(|name| std::env::var_os(name))
}

/// Chemins du **helper** : les surcharges ne sont lues que si
/// `overrides_allowed` est vrai, c'est-à-dire dans un binaire de test
/// (`cfg(test)` ou feature `testing` du helper, jamais dans le paquet livré,
/// §8.3). Sinon, chemins du vrai système, quel que soit l'environnement.
pub fn for_helper(overrides_allowed: bool) -> SystemPaths {
    if overrides_allowed {
        from_process_env()
    } else {
        SystemPaths::system()
    }
}

/// Dossiers créés par [`prepare_sandbox`] (chemins système, déplacés sous la
/// racine du bac à sable).
pub const SANDBOX_DIRS: &[&str] = &[
    "/etc/nixos/customConfig",
    "/etc/glf/customizer",
    "/var/lib/glfos",
    "/var/log",
    "/run/lock",
    "/run/glf-customizer",
    "/run/glfos-control-center",
    "/run/current-system/sw/bin",
];

/// Prépare l'arborescence d'un bac à sable (`GLFOS_CC_ROOT`, §8.3) : crée les
/// dossiers de [`SANDBOX_DIRS`] sous `paths.root` (`0755`, sauf
/// `/run/glf-customizer` et l'état du Control Center en `0700`).
///
/// Refuse de travailler sur la vraie racine `/`.
pub fn prepare_sandbox(paths: &SystemPaths) -> Result<(), PortError> {
    if !paths.is_sandboxed() {
        return Err(PortError::Other(
            "refusing to prepare a sandbox on the real root '/'".into(),
        ));
    }
    let fs = LocalFileSystem::strict();
    for dir in SANDBOX_DIRS {
        fs.create_dir_all(&paths.resolve(Path::new(dir)), 0o755)?;
    }
    fs.create_dir_all(&paths.staging_root, 0o700)?;
    fs.create_dir_all(&paths.state_dir, 0o700)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_ignores_environment_unless_allowed() {
        assert_eq!(for_helper(false), SystemPaths::system());
    }

    #[test]
    fn sandbox_is_prepared_under_root_only() {
        assert!(prepare_sandbox(&SystemPaths::system()).is_err());
        let tmp = tempfile::tempdir().unwrap();
        let paths = SystemPaths::under_root(tmp.path());
        prepare_sandbox(&paths).unwrap();
        prepare_sandbox(&paths).unwrap();
        assert!(paths.custom_config().is_dir());
        assert!(paths.glf_update_lock.parent().unwrap().is_dir());
        assert!(paths.staging_root.is_dir());
        assert!(paths.state_dir.is_dir());
        assert!(paths.glf_update.parent().unwrap().is_dir());
    }
}
