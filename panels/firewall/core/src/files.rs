//! Lecture des fichiers du panneau, exécutée dans la `LoadJob` (hors du
//! thread GTK), à travers le port `FileSystem` (§4.3), et données factices du
//! mode `--demo`.

use std::path::PathBuf;

use glfos_core::contract::{FileSystem, PortError};
use glfos_core::SystemPaths;
use glfos_panel_api::{ExpectedFile, NixosPath, PanelError};

use crate::nix::{self, Model, NIX_FILE, SETTINGS_FILE};
use crate::shared::{PortSpec, Protocol, Rule};
use crate::{Features, DESCRIPTOR};

/// Ancien fichier de nix-firewall-mngt (migration « version 0 », §4.6).
pub const LEGACY_FILE: &str = "customConfig/firewall.nix";
/// Import de l'ancien fichier dans `customConfig/default.nix`.
pub const LEGACY_IMPORT: &str = "./firewall.nix";
/// `customConfig/default.nix`, d'où l'import est retiré.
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
    /// `customConfig/GLF-Apps/firewall/settings.json`.
    pub settings: ReadFile,
    /// `customConfig/GLF-Apps/firewall/firewall.nix`.
    pub nix: ReadFile,
    /// `customConfig/firewall.nix` de l'ancienne application.
    pub legacy: ReadFile,
    /// `customConfig/default.nix`, lu seulement si l'ancien fichier existe.
    pub default_nix: Option<ReadFile>,
}

fn path(rel: &str) -> Result<NixosPath, PanelError> {
    NixosPath::new(rel).map_err(|e| PanelError::Other(e.to_string()))
}

fn managed(name: &str) -> Result<NixosPath, PanelError> {
    path(&format!("{}/{name}", DESCRIPTOR.glf_apps_dir()))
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
    let legacy = read(fs, paths, path(LEGACY_FILE)?)?;
    let default_nix = if legacy.content.is_some() {
        Some(read(fs, paths, path(DEFAULT_NIX)?)?)
    } else {
        None
    };
    Ok(Snapshot {
        settings: read(fs, paths, managed(SETTINGS_FILE)?)?,
        nix: read(fs, paths, managed(NIX_FILE)?)?,
        legacy,
        default_nix,
    })
}

fn present(paths: &SystemPaths, rel: NixosPath, content: &str) -> ReadFile {
    ReadFile {
        real_path: paths.nixos_file(&rel),
        path: rel,
        expected: ExpectedFile::from_content(Some(content.as_bytes())),
        content: Some(content.as_bytes().to_vec()),
    }
}

fn absent(paths: &SystemPaths, rel: NixosPath) -> ReadFile {
    ReadFile {
        real_path: paths.nixos_file(&rel),
        path: rel,
        content: None,
        expected: ExpectedFile::Absent,
    }
}

/// Règles factices : cas courants et cas limites (nom long, accents, règle
/// désactivée, TCP+UDP, plage, ports multiples).
fn demo_rules() -> Vec<Rule> {
    let mut dev = Rule::new(
        "Serveur de développement (Vite, Webpack, Storybook, tests d'intégration)",
        Protocol::Tcp,
        PortSpec::Multiple(vec![3000, 5173, 6006]),
    );
    dev.enabled = false;
    vec![
        Rule::new("SSH", Protocol::Tcp, PortSpec::Single(22)),
        Rule::new(
            "HTTP / HTTPS",
            Protocol::Tcp,
            PortSpec::Multiple(vec![80, 443]),
        ),
        Rule::new("Steam", Protocol::Both, PortSpec::Range(27015, 27030)),
        Rule::new(
            "Écran déporté (é à ç)",
            Protocol::Tcp,
            PortSpec::Single(5900),
        ),
        Rule::new("Jeu LAN", Protocol::Udp, PortSpec::Single(7777)),
        dev,
    ]
}

/// Données factices du mode `--demo` (captures, QA) : aucun accès au système.
pub fn demo_snapshot(paths: &SystemPaths) -> Result<Snapshot, PanelError> {
    let model = Model {
        enable: true,
        rules: demo_rules(),
        trusted: vec!["docker0".into(), "virbr0".into()],
    };
    let sections = model.sections();
    let mut features = Features::default();
    for feature in features.all_mut() {
        feature
            .load(sections.get(feature.name()))
            .map_err(PanelError::Other)?;
    }
    let nix_text = nix::generate_nix(&features);
    let json = nix::encode_settings(&features, &nix_text).map_err(PanelError::Other)?;
    Ok(Snapshot {
        settings: present(paths, managed(SETTINGS_FILE)?, &json),
        nix: present(paths, managed(NIX_FILE)?, &nix_text),
        legacy: absent(paths, path(LEGACY_FILE)?),
        default_nix: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_snapshot_is_consistent_with_its_fingerprint() {
        let paths = SystemPaths::under_root("/nonexistent");
        let snapshot = demo_snapshot(&paths).unwrap();
        let file = nix::decode_settings(snapshot.settings.content.as_deref().unwrap()).unwrap();
        assert_eq!(
            file.check(NIX_FILE, snapshot.nix.content.as_deref()),
            glfos_nix::FingerprintCheck::Unchanged
        );
        assert!(snapshot.legacy.content.is_none());
    }
}
