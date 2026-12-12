//! Lecture des fichiers du panneau, exécutée dans la `LoadJob` (hors du
//! thread GTK), à travers le port `FileSystem` (§4.3).

use std::path::PathBuf;

use glfos_core::contract::{FileSystem, PortError};
use glfos_core::SystemPaths;
use glfos_panel_api::{ExpectedFile, NixosPath, PanelError};

use crate::nix::{NIX_FILE, SETTINGS_FILE};
use crate::DESCRIPTOR;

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
    /// `customConfig/GLF-Apps/{{id}}/settings.json`.
    pub settings: ReadFile,
    /// `customConfig/GLF-Apps/{{id}}/{{id}}.nix`.
    pub nix: ReadFile,
}

fn managed(name: &str) -> Result<NixosPath, PanelError> {
    NixosPath::new(format!("{}/{name}", DESCRIPTOR.glf_apps_dir()))
        .map_err(|e| PanelError::Other(e.to_string()))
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
    Ok(Snapshot {
        settings: read(fs, paths, managed(SETTINGS_FILE)?)?,
        nix: read(fs, paths, managed(NIX_FILE)?)?,
    })
}

/// Données factices du mode `--demo` (captures, QA) : aucun accès au système.
/// À remplacer par des données représentatives du panneau (§8.2, captures).
pub fn demo_snapshot(paths: &SystemPaths) -> Result<Snapshot, PanelError> {
    let absent = |name: &str| -> Result<ReadFile, PanelError> {
        let rel = managed(name)?;
        Ok(ReadFile {
            real_path: paths.nixos_file(&rel),
            path: rel,
            content: None,
            expected: ExpectedFile::Absent,
        })
    };
    Ok(Snapshot {
        settings: absent(SETTINGS_FILE)?,
        nix: absent(NIX_FILE)?,
    })
}
