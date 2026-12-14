//! `settings.json` ↔ `disks.nix` : générateur et lecteur (§4.5).
//!
//! - ce fichier : le Nix généré, le format de `settings.json` ;
//! - [`reader`] : lecture d'un fichier de montages par l'arbre syntaxique
//!   (`glfos_nix::blocks`), pour la reprise des modifications à la main et la
//!   migration de `hardware-configuration.nix`.

pub mod reader;

use glfos_nix::{AttrSet, Expr, Header, NixFile};

use crate::shared::MountEntry;
use crate::{Features, DESCRIPTOR};

/// Module généré, dans `customConfig/GLF-Apps/disks/`.
pub const NIX_FILE: &str = "disks.nix";
/// Fichier de données, à côté.
pub const SETTINGS_FILE: &str = "settings.json";

/// Sections de `settings.json`, une par fonctionnalité qui a des réglages.
pub type Sections = serde_json::Map<String, serde_json::Value>;

/// Contenu de `settings.json` (§4.5).
pub type SettingsFile = glfos_nix::SettingsFile<Sections>;

/// `settings.json` illisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// JSON invalide ou structure inconnue.
    Unreadable(String),
    /// Écrit par une version plus récente : jamais réécrit dans un format
    /// ancien (§4.5).
    FutureVersion(u32),
}

impl From<glfos_nix::SettingsError> for SettingsError {
    fn from(e: glfos_nix::SettingsError) -> Self {
        match e {
            glfos_nix::SettingsError::FutureVersion { found, .. } => {
                SettingsError::FutureVersion(found)
            }
            other => SettingsError::Unreadable(other.to_string()),
        }
    }
}

/// Génère `disks.nix` pour ces montages : sortie déterministe (triés par
/// point de montage), toutes les valeurs échappées par le constructeur. Un
/// montage sans option n'écrit pas `options` (le défaut de NixOS s'applique).
pub fn render(mounts: &[MountEntry]) -> String {
    let mut sorted: Vec<&MountEntry> = mounts.iter().collect();
    sorted.sort_by(|a, b| (&a.mount_point, &a.device).cmp(&(&b.mount_point, &b.device)));
    let mut systems = AttrSet::new();
    for mount in sorted {
        let mut block = AttrSet::new()
            .with("device", mount.device.as_str())
            .with("fsType", mount.fs_type.as_str());
        if !mount.options.is_empty() {
            block.insert(
                "options",
                Expr::list(mount.options.iter().map(|o| Expr::string(o.as_str()))),
            );
        }
        systems.insert(mount.mount_point.as_str(), block);
    }
    let mut body = AttrSet::new();
    if !systems.is_empty() {
        body.insert("fileSystems", systems);
    }
    NixFile::module(&[], body)
        .with_header(Header::new(DESCRIPTOR.id, DESCRIPTOR.data_version))
        .render()
        // Invariant : les clés sont des chaînes quotées par le constructeur et
        // les points de montage sont validés (sans caractère de contrôle).
        .unwrap_or_default()
}

/// Génère `disks.nix` d'après les fonctionnalités chargées.
pub fn generate_nix(features: &Features) -> String {
    render(features.mounts.items())
}

/// Produit `settings.json` pour des sections et le `.nix` qui en est généré.
pub fn encode_sections(sections: Sections, nix: &str) -> String {
    let mut file = SettingsFile::new(DESCRIPTOR.id, DESCRIPTOR.data_version, sections);
    file.record(NIX_FILE, nix.as_bytes());
    file.encode()
}

/// Sections de `settings.json` pour ces montages.
pub fn sections_of(mounts: &[MountEntry]) -> Result<Sections, String> {
    use crate::Feature;
    let mut feature = crate::mounts::Mounts::default();
    feature.load(Some(&serde_json::json!({ "items": mounts })))?;
    let mut sections = Sections::new();
    sections.insert(feature.name().to_owned(), feature.save()?);
    Ok(sections)
}

/// Produit `settings.json` pour l'état courant et le `.nix` qui en est généré.
pub fn encode_settings(features: &Features, nix: &str) -> Result<String, String> {
    let mut sections = Sections::new();
    for feature in features.all() {
        sections.insert(feature.name().to_owned(), feature.save()?);
    }
    Ok(encode_sections(sections, nix))
}

/// Relit `settings.json`, en vérifiant la version avant la structure.
pub fn decode_settings(bytes: &[u8]) -> Result<SettingsFile, SettingsError> {
    Ok(SettingsFile::decode(
        bytes,
        DESCRIPTOR.id,
        DESCRIPTOR.data_version,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Feature;

    fn mount(mp: &str, device: &str, fs: &str, options: &[&str]) -> MountEntry {
        MountEntry {
            device: device.into(),
            mount_point: mp.into(),
            fs_type: fs.into(),
            options: options.iter().map(|o| (*o).to_owned()).collect(),
        }
    }

    #[test]
    fn generation_is_deterministic_with_header() {
        let a = mount(
            "/media/b",
            "/dev/disk/by-uuid/2",
            "btrfs",
            &["defaults", "compress=zstd"],
        );
        let b = mount(
            "/media/a",
            "/dev/disk/by-uuid/1",
            "ext4",
            &["defaults", "nofail"],
        );
        let nix = render(&[a.clone(), b.clone()]);
        assert_eq!(nix, render(&[b, a]));
        assert!(nix.starts_with("# glfos-control-center: panel=disks version=1\n"));
        assert!(nix.find("/media/a").unwrap() < nix.find("/media/b").unwrap());
        assert!(nix.contains("fsType = \"btrfs\";"), "{nix}");
        assert!(nix.contains("\"compress=zstd\""), "{nix}");
    }

    #[test]
    fn values_are_escaped() {
        let nix = render(&[mount(
            "/media/a",
            "/dev/disk/by-label/\"x\" ${y}",
            "ext4",
            &[],
        )]);
        assert!(nix.contains("\\\"x\\\""), "{nix}");
        assert!(nix.contains("\\${y}"), "{nix}");
        assert!(!nix.contains("options"), "{nix}");
        assert!(glfos_nix::NixDocument::parse(&nix).is_ok());
    }

    #[test]
    fn empty_module_is_valid() {
        let nix = render(&[]);
        assert!(glfos_nix::NixDocument::parse(&nix).is_ok(), "{nix}");
    }

    #[test]
    fn settings_round_trip_and_versions() {
        let mut features = Features::for_tests();
        features.mounts.load(None).unwrap();
        let json = encode_settings(&features, "x").unwrap();
        let file = decode_settings(json.as_bytes()).unwrap();
        assert_eq!(
            file.check(NIX_FILE, Some(b"x")),
            glfos_nix::FingerprintCheck::Unchanged
        );
        assert_eq!(
            file.check(NIX_FILE, Some(b"y")),
            glfos_nix::FingerprintCheck::Modified
        );
        let future = json.replace("\"data_version\": 1", "\"data_version\": 9");
        assert_eq!(
            decode_settings(future.as_bytes()),
            Err(SettingsError::FutureVersion(9))
        );
        let other = json.replace("\"panel\": \"disks\"", "\"panel\": \"other\"");
        assert!(matches!(
            decode_settings(other.as_bytes()),
            Err(SettingsError::Unreadable(_))
        ));
    }
}
