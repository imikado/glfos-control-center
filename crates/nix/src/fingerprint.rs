//! Empreintes des `.nix` générés et format commun de `settings.json`
//! (spec §4.5, « Empreinte du `.nix` dans `settings.json` »).
//!
//! ```json
//! {
//!   "panel": "firewall",
//!   "data_version": 1,
//!   "generated": {
//!     "firewall.nix": { "sha256": "9f2c…", "generator": "glfos-control-center 1.0.0" }
//!   },
//!   "settings": { … une section par fonctionnalité … }
//! }
//! ```
//!
//! L'empreinte est un SHA-256 des **octets exacts** écrits
//! ([`Fingerprint`], défini dans `glfos-panel-api` et réexporté ici).
//! [`FingerprintCheck`] traduit le tableau de §4.5 : faut-il relire le `.nix` ?

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub use glfos_panel_api::Fingerprint;

/// Programme inscrit dans `generated.<fichier>.generator`.
pub const GENERATOR: &str = concat!("glfos-control-center ", env!("CARGO_PKG_VERSION"));

/// Empreinte d'un fichier généré, telle qu'enregistrée dans `settings.json`.
///
/// ```
/// use glfos_nix::Generated;
/// let g = Generated::of(b"abc");
/// assert_eq!(g.sha256.as_str(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
/// assert!(g.generator.starts_with("glfos-control-center "));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Generated {
    /// SHA-256 des octets exacts écrits.
    pub sha256: Fingerprint,
    /// Programme qui l'a écrit ([`GENERATOR`]).
    pub generator: String,
}

impl Generated {
    /// Empreinte de `bytes`, avec le générateur courant.
    pub fn of(bytes: &[u8]) -> Self {
        Generated {
            sha256: Fingerprint::of(bytes),
            generator: GENERATOR.to_owned(),
        }
    }
}

/// Que faire du `.nix` au chargement (tableau de §4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FingerprintCheck {
    /// Empreinte identique : le JSON suffit, le `.nix` n'est pas relu.
    Unchanged,
    /// `.nix` modifié à la main : le relire avec le lecteur du panneau.
    Modified,
    /// `.nix` présent mais aucune empreinte enregistrée (JSON absent, ou
    /// fichier non listé) : relire le `.nix`, comme une migration.
    NotRecorded,
    /// `.nix` absent : le JSON suffit, le `.nix` sera régénéré à la prochaine
    /// application (à signaler dans le résumé).
    Missing,
}

impl FingerprintCheck {
    /// Compare l'empreinte enregistrée (`None` : JSON absent ou fichier non
    /// listé) au contenu actuel du `.nix` (`None` : fichier absent).
    ///
    /// ```
    /// use glfos_nix::{FingerprintCheck, Generated};
    /// let g = Generated::of(b"{ }\n");
    /// assert_eq!(FingerprintCheck::compare(Some(&g), Some(b"{ }\n")), FingerprintCheck::Unchanged);
    /// assert_eq!(FingerprintCheck::compare(Some(&g), Some(b"{ a = 1; }\n")), FingerprintCheck::Modified);
    /// assert_eq!(FingerprintCheck::compare(None, Some(b"{ }\n")), FingerprintCheck::NotRecorded);
    /// assert_eq!(FingerprintCheck::compare(Some(&g), None), FingerprintCheck::Missing);
    /// ```
    pub fn compare(recorded: Option<&Generated>, current: Option<&[u8]>) -> Self {
        match (recorded, current) {
            (_, None) => FingerprintCheck::Missing,
            (None, Some(_)) => FingerprintCheck::NotRecorded,
            (Some(g), Some(bytes)) if g.sha256 == Fingerprint::of(bytes) => {
                FingerprintCheck::Unchanged
            }
            (Some(_), Some(_)) => FingerprintCheck::Modified,
        }
    }

    /// Vrai si le `.nix` doit être relu par le lecteur du panneau.
    pub fn needs_reading(self) -> bool {
        matches!(
            self,
            FingerprintCheck::Modified | FingerprintCheck::NotRecorded
        )
    }
}

/// `settings.json` illisible ou inutilisable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    /// JSON invalide ou structure inconnue.
    #[error("settings.json is unreadable: {0}")]
    Unreadable(String),
    /// Écrit par une version plus récente : jamais réécrit dans un format
    /// ancien (retour arrière, §4.5). Le panneau passe en `Degraded`.
    #[error("settings.json has data_version {found}, newer than the supported {supported}")]
    FutureVersion {
        /// Version trouvée.
        found: u32,
        /// Version la plus récente connue du panneau.
        supported: u32,
    },
    /// Le fichier appartient à un autre panneau.
    #[error("settings.json belongs to panel {found:?}, expected {expected:?}")]
    WrongPanel {
        /// Panneau inscrit dans le fichier.
        found: String,
        /// Panneau attendu.
        expected: String,
    },
}

/// Contenu de `settings.json` : enveloppe commune, `settings` propre au
/// panneau (une section par fonctionnalité, §4.8).
///
/// ```
/// use glfos_nix::{SettingsFile, SettingsError};
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
/// struct Sections { rules: Vec<u16> }
///
/// let mut file = SettingsFile::new("firewall", 1, Sections { rules: vec![22] });
/// file.record("firewall.nix", b"{ }\n");
/// let json = file.encode();
/// let back = SettingsFile::<Sections>::decode(json.as_bytes(), "firewall", 1).unwrap();
/// assert_eq!(back, file);
///
/// let future = json.replace("\"data_version\": 1", "\"data_version\": 2");
/// assert_eq!(
///     SettingsFile::<Sections>::decode(future.as_bytes(), "firewall", 1),
///     Err(SettingsError::FutureVersion { found: 2, supported: 1 })
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsFile<S> {
    /// Identifiant du panneau.
    pub panel: String,
    /// Version du format des données.
    pub data_version: u32,
    /// Empreintes des `.nix` générés, par nom de fichier (relatif au dossier
    /// du panneau dans `GLF-Apps/`).
    #[serde(default)]
    pub generated: BTreeMap<String, Generated>,
    /// Données du panneau.
    pub settings: S,
}

impl<S> SettingsFile<S> {
    /// Nouveau fichier, sans empreinte.
    pub fn new(panel: impl Into<String>, data_version: u32, settings: S) -> Self {
        SettingsFile {
            panel: panel.into(),
            data_version,
            generated: BTreeMap::new(),
            settings,
        }
    }

    /// Enregistre l'empreinte de `bytes`, contenu exact écrit dans `file`.
    pub fn record(&mut self, file: impl Into<String>, bytes: &[u8]) -> &mut Self {
        self.generated.insert(file.into(), Generated::of(bytes));
        self
    }

    /// Ce qu'il faut faire du `.nix` `file`, dont le contenu actuel est
    /// `current` (`None` : absent).
    pub fn check(&self, file: &str, current: Option<&[u8]>) -> FingerprintCheck {
        FingerprintCheck::compare(self.generated.get(file), current)
    }
}

impl<S: Serialize> SettingsFile<S> {
    /// JSON indenté, terminé par une fin de ligne. Les clés de `generated`
    /// sont triées : même contenu, mêmes octets.
    pub fn encode(&self) -> String {
        // `serde_json` n'échoue que sur une clé de map non textuelle ou une
        // implémentation `Serialize` qui renvoie une erreur ; l'enveloppe n'a
        // que des clés textuelles. Une erreur du `S` du panneau donne un JSON
        // vide plutôt qu'une panique, refusé ensuite par `decode`.
        let mut json = serde_json::to_string_pretty(self).unwrap_or_default();
        json.push('\n');
        json
    }
}

impl<S: DeserializeOwned> SettingsFile<S> {
    /// Relit `settings.json` du panneau `panel`, en vérifiant la version
    /// **avant** la structure : un fichier d'une version future est refusé
    /// sans être interprété. Une version plus ancienne est acceptée si sa
    /// structure se lit encore en `S` ; sinon, lire d'abord [`peek`] puis
    /// migrer depuis un `serde_json::Value`.
    pub fn decode(bytes: &[u8], panel: &str, supported: u32) -> Result<Self, SettingsError> {
        let (found_panel, version) = peek(bytes)?;
        if version > supported {
            return Err(SettingsError::FutureVersion {
                found: version,
                supported,
            });
        }
        if found_panel != panel {
            return Err(SettingsError::WrongPanel {
                found: found_panel,
                expected: panel.to_owned(),
            });
        }
        serde_json::from_slice(bytes).map_err(|e| SettingsError::Unreadable(e.to_string()))
    }
}

/// Panneau et `data_version` d'un `settings.json`, sans lire `settings`.
///
/// ```
/// let json = br#"{ "panel": "disks", "data_version": 3, "settings": {} }"#;
/// assert_eq!(glfos_nix::fingerprint::peek(json), Ok(("disks".to_owned(), 3)));
/// assert!(glfos_nix::fingerprint::peek(b"{").is_err());
/// ```
pub fn peek(bytes: &[u8]) -> Result<(String, u32), SettingsError> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| SettingsError::Unreadable(e.to_string()))?;
    let version = value
        .get("data_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| SettingsError::Unreadable("missing data_version".into()))?;
    let version = u32::try_from(version).unwrap_or(u32::MAX);
    let panel = value
        .get("panel")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| SettingsError::Unreadable("missing panel".into()))?;
    Ok((panel.to_owned(), version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn future_version_is_refused_before_the_structure() {
        // `settings` n'a pas la forme attendue, mais la version future est
        // signalée en premier.
        let json = br#"{"panel":"x","data_version":7,"settings":"???"}"#;
        assert_eq!(
            SettingsFile::<Vec<u8>>::decode(json, "x", 1),
            Err(SettingsError::FutureVersion {
                found: 7,
                supported: 1
            })
        );
    }

    #[test]
    fn wrong_panel_and_bad_structure() {
        let json = br#"{"panel":"x","data_version":1,"settings":[1]}"#;
        assert!(matches!(
            SettingsFile::<Vec<u8>>::decode(json, "y", 1),
            Err(SettingsError::WrongPanel { .. })
        ));
        assert!(matches!(
            SettingsFile::<String>::decode(json, "x", 1),
            Err(SettingsError::Unreadable(_))
        ));
        assert!(SettingsFile::<Vec<u8>>::decode(json, "x", 1).is_ok());
    }

    #[test]
    fn encoding_is_stable() {
        let mut a = SettingsFile::new("p", 1, vec![1u8]);
        a.record("b.nix", b"b").record("a.nix", b"a");
        let mut b = SettingsFile::new("p", 1, vec![1u8]);
        b.record("a.nix", b"a").record("b.nix", b"b");
        assert_eq!(a.encode(), b.encode());
        assert!(a.encode().ends_with("}\n"));
        assert_eq!(a.check("a.nix", Some(b"a")), FingerprintCheck::Unchanged);
        assert!(a.check("c.nix", Some(b"c")).needs_reading());
    }
}
