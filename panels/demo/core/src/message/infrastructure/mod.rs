//! Lecture des fichiers du panneau, exécutée dans la `LoadJob` (hors thread GTK).

use std::path::PathBuf;

use glfos_core::contract::{FileSystem, PortError};
use glfos_core::SystemPaths;
use glfos_panel_api::{ExpectedFile, NixosPath, PanelError};

use crate::nix::{NIX_FILE, SETTINGS_FILE};
use crate::DESCRIPTOR;

/// Ancien fichier repris par la migration « version 0 » de la démonstration.
pub const LEGACY_FILE: &str = "customConfig/demo.nix";
/// Son import dans `customConfig/default.nix`.
pub const LEGACY_IMPORT: &str = "./demo.nix";
/// Fichier de l'utilisateur où se trouve l'import.
pub const DEFAULT_NIX: &str = "customConfig/default.nix";

/// Un fichier tel que lu : contenu (`None` si absent), état attendu, chemin réel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFile {
    /// Chemin relatif à `/etc/nixos`.
    pub path: NixosPath,
    /// Chemin réel (messages d'erreur, §5.8).
    pub real_path: PathBuf,
    /// Contenu.
    pub content: Option<Vec<u8>>,
    /// État attendu, à reporter dans les `FileOp`.
    pub expected: ExpectedFile,
}

/// Tout ce que lit le panneau, en une fois.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// `GLF-Apps/demo/settings.json`.
    pub settings: ReadFile,
    /// `GLF-Apps/demo/demo.nix`.
    pub nix: ReadFile,
    /// Ancien fichier `customConfig/demo.nix`.
    pub legacy: ReadFile,
    /// `customConfig/default.nix` (lu seulement si l'ancien fichier existe).
    pub default_nix: Option<ReadFile>,
}

fn path(p: &str) -> Result<NixosPath, PanelError> {
    NixosPath::new(p).map_err(|e| PanelError::Other(e.to_string()))
}

fn read(fs: &dyn FileSystem, paths: &SystemPaths, rel: NixosPath) -> Result<ReadFile, PanelError> {
    let real_path = paths.nixos_file(&rel);
    let (content, expected) = fs.read_expected(&real_path).map_err(|e| match e {
        PortError::Io { path, message } => PanelError::Read { path, message },
        other => PanelError::Read {
            path: real_path.clone(),
            message: other.to_string(),
        },
    })?;
    Ok(ReadFile {
        path: rel,
        real_path,
        content,
        expected,
    })
}

/// Lit les fichiers du panneau. Une erreur de lecture est une erreur (le
/// panneau passera en `Degraded`), jamais un fichier « absent ».
pub fn read_snapshot(fs: &dyn FileSystem, paths: &SystemPaths) -> Result<Snapshot, PanelError> {
    let dir = DESCRIPTOR.glf_apps_dir();
    let settings = read(fs, paths, path(&format!("{dir}/{SETTINGS_FILE}"))?)?;
    let nix = read(fs, paths, path(&format!("{dir}/{NIX_FILE}"))?)?;
    let legacy = read(fs, paths, path(LEGACY_FILE)?)?;
    let default_nix = if legacy.content.is_some() {
        Some(read(fs, paths, path(DEFAULT_NIX)?)?)
    } else {
        None
    };
    Ok(Snapshot {
        settings,
        nix,
        legacy,
        default_nix,
    })
}

/// Données factices du mode `--demo` : un système où le panneau n'a jamais
/// été utilisé. Aucun accès au système.
pub fn demo_snapshot(paths: &SystemPaths) -> Result<Snapshot, PanelError> {
    let absent = |rel: &str| -> Result<ReadFile, PanelError> {
        let rel = path(rel)?;
        Ok(ReadFile {
            real_path: paths.nixos_file(&rel),
            path: rel,
            content: None,
            expected: ExpectedFile::Absent,
        })
    };
    let dir = DESCRIPTOR.glf_apps_dir();
    Ok(Snapshot {
        settings: absent(&format!("{dir}/{SETTINGS_FILE}"))?,
        nix: absent(&format!("{dir}/{NIX_FILE}"))?,
        legacy: absent(LEGACY_FILE)?,
        default_nix: None,
    })
}
