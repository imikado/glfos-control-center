//! Programmes externes du panneau, par **chemin absolu fixé à la
//! compilation** (§8.1) : `package.nix` définit `GLFOS_CC_LSBLK`,
//! `GLFOS_CC_SGDISK`, `GLFOS_CC_MKFS_EXT4`. Sans valeur (développement), repli
//! sur le système courant, dossier de root. Jamais lus à l'exécution, jamais
//! cherchés dans `PATH`.

use std::path::PathBuf;

/// Dossier des programmes du système courant (appartient à root).
pub const CURRENT_SYSTEM_BIN: &str = "/run/current-system/sw/bin";

fn pick(fixed: Option<&str>, name: &str) -> PathBuf {
    match fixed {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => PathBuf::from(CURRENT_SYSTEM_BIN).join(name),
    }
}

/// Chemins des programmes utilisés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Programs {
    /// `lsblk`.
    pub lsblk: PathBuf,
    /// `sgdisk`.
    pub sgdisk: PathBuf,
    /// `mkfs.ext4`.
    pub mkfs_ext4: PathBuf,
}

impl Programs {
    /// Chemins fixés à la compilation (ou replis de développement).
    pub fn from_build() -> Self {
        Programs {
            lsblk: pick(option_env!("GLFOS_CC_LSBLK"), "lsblk"),
            sgdisk: pick(option_env!("GLFOS_CC_SGDISK"), "sgdisk"),
            mkfs_ext4: pick(option_env!("GLFOS_CC_MKFS_EXT4"), "mkfs.ext4"),
        }
    }

    /// Dans les tests, trois programmes sous un même dossier.
    pub fn in_dir(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        Programs {
            lsblk: dir.join("lsblk"),
            sgdisk: dir.join("sgdisk"),
            mkfs_ext4: dir.join("mkfs.ext4"),
        }
    }
}

/// Arguments de l'unique appel à `lsblk`.
pub fn lsblk_args() -> Vec<String> {
    vec![
        "--json".into(),
        "-b".into(),
        "-o".into(),
        super::LSBLK_COLUMNS.into(),
    ]
}
