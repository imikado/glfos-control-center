//! Lecture des fichiers du panneau, exécutée dans la `LoadJob` (hors du
//! thread GTK), à travers le port `FileSystem` (§4.3), et données factices du
//! mode `--demo`.
//!
//! Le panneau ne gère aucun fichier de `GLF-Apps/` : il lit `customized.nix`,
//! `glf-customizer-state.nix`, `flake.nix` et `configuration.nix` de
//! `/etc/nixos` (formats inchangés, §5.1) et, en lecture seule, le catalogue
//! du mode avancé publié par glf-os et `os-release`.

use std::path::PathBuf;

use glfos_core::contract::{FileSystem, PortError};
use glfos_core::SystemPaths;
use glfos_customized::accounts::Accounts;
use glfos_customized::state::{render_state, State, DESKTOP_SHELLS};
use glfos_customized::writer::{persistent_body, plan_persistent};
use glfos_panel_api::{ExpectedFile, NixosPath, PanelError};

use crate::shared::{Facts, Reading};
use crate::system_info::infrastructure::read_facts;

/// `/etc/nixos/customized.nix`.
pub const CUSTOMIZED_FILE: &str = "customized.nix";
/// `/etc/nixos/glf-customizer-state.nix`.
pub const STATE_FILE: &str = "glf-customizer-state.nix";
/// `/etc/nixos/flake.nix`.
pub const FLAKE_FILE: &str = "flake.nix";
/// `/etc/nixos/configuration.nix`.
pub const CONFIGURATION_FILE: &str = "configuration.nix";
/// Catalogue du mode avancé, sous `/etc/glf/customizer/`.
pub const ADVANCED_FILE: &str = "advanced.json";

/// Un fichier de `/etc/nixos` tel que lu : contenu (`None` si absent), état
/// attendu, chemin réel.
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

/// Un fichier en lecture seule hors de `/etc/nixos`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plain {
    /// Chemin réel.
    pub real_path: PathBuf,
    /// Contenu (`None` si absent).
    pub content: Option<Vec<u8>>,
}

/// Tout ce que lit le panneau, en une fois.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// `/etc/glf/customizer/advanced.json`.
    pub advanced: Plain,
    /// `customized.nix`.
    pub customized: ReadFile,
    /// `glf-customizer-state.nix`.
    pub state: ReadFile,
    /// `flake.nix`.
    pub flake: ReadFile,
    /// `configuration.nix`.
    pub configuration: ReadFile,
    /// Shells graphiques présents dans `sw/bin` de la génération active.
    pub shells: Vec<String>,
    /// Version, génération.
    pub facts: Facts,
}

fn path(rel: &str) -> Result<NixosPath, PanelError> {
    NixosPath::new(rel).map_err(|e| PanelError::Other(e.to_string()))
}

fn read_error(real_path: &std::path::Path, e: PortError) -> PanelError {
    match e {
        PortError::Io { path, message } => PanelError::Read { path, message },
        other => PanelError::Read {
            path: real_path.to_path_buf(),
            message: other.to_string(),
        },
    }
}

fn read(fs: &dyn FileSystem, paths: &SystemPaths, rel: &str) -> Result<ReadFile, PanelError> {
    let rel = path(rel)?;
    let real_path = paths.nixos_file(&rel);
    let (content, expected) = fs
        .read_expected(&real_path)
        .map_err(|e| read_error(&real_path, e))?;
    Ok(ReadFile {
        path: rel,
        real_path,
        content,
        expected,
    })
}

/// Lit les fichiers du panneau. Une erreur de lecture d'un fichier de
/// configuration est une erreur (le panneau passera en `Degraded`), jamais un
/// fichier « absent ». Les informations en lecture seule, elles, sont
/// signalées inconnues sans bloquer le panneau.
pub fn read_snapshot(fs: &dyn FileSystem, paths: &SystemPaths) -> Result<Snapshot, PanelError> {
    let bin = paths.current_system.join("sw/bin");
    let mut shells = Vec::new();
    for (_, shell) in DESKTOP_SHELLS {
        if fs
            .metadata(&bin.join(shell))
            .map_err(|e| read_error(&bin, e))?
            .is_some()
        {
            shells.push((*shell).to_owned());
        }
    }
    let advanced_path = paths.glf_customizer_catalog_dir.join(ADVANCED_FILE);
    let advanced = Plain {
        content: fs
            .read(&advanced_path)
            .map_err(|e| read_error(&advanced_path, e))?,
        real_path: advanced_path,
    };
    Ok(Snapshot {
        advanced,
        customized: read(fs, paths, CUSTOMIZED_FILE)?,
        state: read(fs, paths, STATE_FILE)?,
        flake: read(fs, paths, FLAKE_FILE)?,
        configuration: read(fs, paths, CONFIGURATION_FILE)?,
        shells,
        facts: read_facts(fs, paths)?,
    })
}

fn present(paths: &SystemPaths, rel: &str, content: &str) -> Result<ReadFile, PanelError> {
    let rel = path(rel)?;
    Ok(ReadFile {
        real_path: paths.nixos_file(&rel),
        path: rel,
        expected: ExpectedFile::from_content(Some(content.as_bytes())),
        content: Some(content.as_bytes().to_vec()),
    })
}

/// Données factices du mode `--demo` (captures, QA) : un système standard,
/// GNOME, canal `main`, nom de machine choisi ; aucun accès au système.
pub fn demo_snapshot(paths: &SystemPaths) -> Result<Snapshot, PanelError> {
    let advanced = Plain {
        real_path: paths.glf_customizer_catalog_dir.join(ADVANCED_FILE),
        content: Some(include_bytes!("demo/advanced.json").to_vec()),
    };
    let body = persistent_body(
        Some(("networking.hostName", "glf-salon")),
        &Accounts::default(),
    );
    let customized = plan_persistent(None, body.as_deref())
        .ok()
        .flatten()
        .and_then(|edit| edit.apply(None))
        .ok_or_else(|| PanelError::Other("demo customized.nix".into()))?;
    let mut state = State::default();
    state
        .advanced
        .values
        .insert("hostname".into(), "glf-salon".into());
    let flake = format!(
        "# GLF-FLAKE-SCHEMA: 2\n{{\n  inputs = {{\n    glf-channels.url = \"{}\";\n    glf.url = \"{}\";\n  }};\n}}\n",
        glfos_nix::flake::Channel::Main.channels_url(),
        glfos_nix::flake::Channel::Main.glf_url(),
    );
    Ok(Snapshot {
        advanced,
        customized: present(paths, CUSTOMIZED_FILE, &customized)?,
        state: present(paths, STATE_FILE, &render_state(&state))?,
        flake: present(paths, FLAKE_FILE, &flake)?,
        configuration: present(
            paths,
            CONFIGURATION_FILE,
            "{ ... }: {\n  networking.hostName = \"GLF-OS\";\n}\n",
        )?,
        shells: vec!["gnome-shell".into()],
        facts: Facts {
            os_name: Reading::Known("GLF-OS (Rising) 26.11".into()),
            os_version: Reading::Known("26.11".into()),
            build: Reading::Known("26.11.20261202.ddb397f".into()),
            generation: Reading::Known("42".into()),
        },
    })
}
