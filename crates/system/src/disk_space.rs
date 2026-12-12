//! Espace disque avant d'appliquer (spec §5.5, §5.8).
//!
//! - `/nix/store` : même seuil que glf-update 1.5.0 (`_check_disk_space` :
//!   10 Gio libres, calculés en Gio entiers à partir de `df`), vérifié dans
//!   l'interface **avant** de demander le mot de passe.
//! - `/boot` : assez de place pour une nouvelle génération (noyau + initrd
//!   de la génération courante, plus une marge), cause fréquente d'échec en
//!   mode `boot`.
//!
//! Un chemin absent (bac à sable) est mesuré sur son plus proche parent
//! existant, comme `df`.
//!
//! **Bloquant** : à appeler hors du thread GTK (§7).

use std::path::{Path, PathBuf};

use glfos_core::contract::PortError;
use glfos_core::SystemPaths;

use crate::fs::io_error;

/// Seuil de glf-update sur `/nix/store` : 10 Gio.
pub const NIX_STORE_MIN_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// Marge ajoutée à la taille d'une génération sur `/boot`.
pub const BOOT_MARGIN_BYTES: u64 = 16 * 1024 * 1024;
/// Besoin sur `/boot` quand la génération courante n'est pas lisible.
pub const BOOT_FALLBACK_BYTES: u64 = 256 * 1024 * 1024;

/// Espace d'un système de fichiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    /// Octets disponibles pour un utilisateur ordinaire (`f_bavail`).
    pub available: u64,
    /// Taille totale.
    pub total: u64,
}

/// Résultat d'une vérification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceCheck {
    /// Chemin vérifié.
    pub path: PathBuf,
    /// Octets disponibles.
    pub available: u64,
    /// Octets nécessaires.
    pub required: u64,
}

impl SpaceCheck {
    /// Vrai si l'espace suffit.
    pub fn is_enough(&self) -> bool {
        self.available >= self.required
    }
}

/// Espace du système de fichiers qui contient `path` (ou son plus proche
/// parent existant).
pub fn space_of(path: &Path) -> Result<Space, PortError> {
    let mut probe = path;
    loop {
        match rustix::fs::statvfs(probe) {
            Ok(st) => {
                return Ok(Space {
                    available: st.f_bavail.saturating_mul(st.f_frsize),
                    total: st.f_blocks.saturating_mul(st.f_frsize),
                })
            }
            Err(rustix::io::Errno::NOENT) => match probe.parent() {
                Some(parent) => probe = parent,
                None => return Err(io_error(path, "no existing parent")),
            },
            Err(e) => return Err(io_error(path, std::io::Error::from(e))),
        }
    }
}

/// Vérification de l'espace libre sur `/nix/store` et `/boot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskSpaceChecker {
    nix_store: PathBuf,
    boot: PathBuf,
    current_system: PathBuf,
}

impl DiskSpaceChecker {
    /// Chemins de `paths` (bac à sable compris).
    pub fn new(paths: &SystemPaths) -> Self {
        DiskSpaceChecker {
            nix_store: paths.resolve(Path::new("/nix/store")),
            boot: paths.resolve(Path::new("/boot")),
            current_system: paths.current_system.clone(),
        }
    }

    /// `/nix/store` : au moins 10 Gio libres (seuil de glf-update).
    pub fn check_nix_store(&self) -> Result<SpaceCheck, PortError> {
        // glf-update compte en Gio entiers (`available_kb / 1024 / 1024`) :
        // il faut donc 10 Gio pleins, ce qu'exprime la comparaison en octets.
        let space = space_of(&self.nix_store)?;
        Ok(SpaceCheck {
            path: self.nix_store.clone(),
            available: space.available,
            required: NIX_STORE_MIN_BYTES,
        })
    }

    /// Taille estimée d'une génération sur `/boot` : noyau et initrd de la
    /// génération courante, plus une marge.
    pub fn boot_generation_size(&self) -> u64 {
        let size = |name: &str| {
            std::fs::metadata(self.current_system.join(name))
                .map(|m| m.len())
                .ok()
        };
        match (size("kernel"), size("initrd")) {
            (Some(kernel), Some(initrd)) => kernel + initrd + BOOT_MARGIN_BYTES,
            _ => BOOT_FALLBACK_BYTES,
        }
    }

    /// `/boot` : place pour une nouvelle génération.
    pub fn check_boot(&self) -> Result<SpaceCheck, PortError> {
        let space = space_of(&self.boot)?;
        Ok(SpaceCheck {
            path: self.boot.clone(),
            available: space.available,
            required: self.boot_generation_size(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_path_is_measured_on_its_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let space = space_of(&tmp.path().join("a/b/c")).unwrap();
        assert!(space.total > 0);
        assert!(space.available <= space.total);
    }

    #[test]
    fn checks_in_a_sandbox() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = SystemPaths::under_root(tmp.path());
        let checker = DiskSpaceChecker::new(&paths);
        let store = checker.check_nix_store().unwrap();
        assert_eq!(store.required, 10 * 1024 * 1024 * 1024);
        assert_eq!(store.is_enough(), store.available >= store.required);
        assert_eq!(checker.boot_generation_size(), BOOT_FALLBACK_BYTES);

        std::fs::create_dir_all(&paths.current_system).unwrap();
        std::fs::write(paths.current_system.join("kernel"), vec![0u8; 1000]).unwrap();
        std::fs::write(paths.current_system.join("initrd"), vec![0u8; 24]).unwrap();
        assert_eq!(checker.boot_generation_size(), 1024 + BOOT_MARGIN_BYTES);
        let boot = checker.check_boot().unwrap();
        assert_eq!(boot.required, 1024 + BOOT_MARGIN_BYTES);
    }

    #[test]
    fn enough_is_inclusive() {
        let check = SpaceCheck {
            path: "/".into(),
            available: 10,
            required: 10,
        };
        assert!(check.is_enough());
    }
}
