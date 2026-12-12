//! Chemin relatif à `/etc/nixos`, utilisé par les opérations sur fichiers.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Chemin **relatif à `/etc/nixos`** d'un fichier visé par une [`FileOp`](crate::FileOp),
/// par exemple `customConfig/GLF-Apps/firewall/firewall.nix` (spec §4.4, §4.6).
///
/// La forme est vérifiée à la construction et à la désérialisation : pas de
/// chemin absolu, pas de composant vide, `.` ou `..`, pas de `\` ni de
/// caractère de contrôle. Cela ne remplace pas la **liste blanche** du helper
/// (§5.2) : c'est un premier filtre, qui rend les chemins comparables.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct NixosPath(String);

/// Chemin refusé par [`NixosPath::new`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid path relative to /etc/nixos {path:?}: {reason}")]
pub struct NixosPathError {
    /// Chemin refusé.
    pub path: String,
    /// Raison, en anglais.
    pub reason: &'static str,
}

/// Longueur maximale d'un chemin (octets).
pub const MAX_NIXOS_PATH_LEN: usize = 512;

impl NixosPath {
    /// Construit un chemin après vérification de sa forme.
    pub fn new(path: impl Into<String>) -> Result<Self, NixosPathError> {
        let path = path.into();
        let err = |reason| NixosPathError {
            path: path.clone(),
            reason,
        };
        if path.is_empty() {
            return Err(err("empty path"));
        }
        if path.len() > MAX_NIXOS_PATH_LEN {
            return Err(err("path too long"));
        }
        if path.starts_with('/') {
            return Err(err("absolute path"));
        }
        if path.chars().any(|c| c.is_control() || c == '\\') {
            return Err(err("forbidden character"));
        }
        if path
            .split('/')
            .any(|c| c.is_empty() || c == "." || c == "..")
        {
            return Err(err("empty, '.' or '..' component"));
        }
        Ok(NixosPath(path))
    }

    /// Le chemin, sous forme de texte (séparateur `/`).
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Composants du chemin.
    pub fn components(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    /// Vrai si le chemin est `prefix` ou se trouve sous le dossier `prefix`.
    pub fn is_under(&self, prefix: &str) -> bool {
        let prefix = prefix.trim_end_matches('/');
        self.0 == prefix
            || (self.0.starts_with(prefix) && self.0.as_bytes().get(prefix.len()) == Some(&b'/'))
    }
}

impl fmt::Display for NixosPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for NixosPath {
    type Error = NixosPathError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        NixosPath::new(value)
    }
}

impl TryFrom<&str> for NixosPath {
    type Error = NixosPathError;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        NixosPath::new(value)
    }
}

impl From<NixosPath> for String {
    fn from(value: NixosPath) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_relative_paths() {
        let p = NixosPath::new("customConfig/GLF-Apps/firewall/firewall.nix").unwrap();
        assert!(p.is_under("customConfig/GLF-Apps"));
        assert!(p.is_under("customConfig/GLF-Apps/"));
        assert!(!p.is_under("customConfig/GLF"));
        assert_eq!(p.components().count(), 4);
    }

    #[test]
    fn rejects_dangerous_paths() {
        for bad in [
            "",
            "/etc/passwd",
            "a/../b",
            "a//b",
            "./a",
            "a/",
            "a\\b",
            "a\nb",
            "a\0b",
        ] {
            assert!(NixosPath::new(bad).is_err(), "{bad:?} accepted");
        }
        assert!(NixosPath::new("a".repeat(MAX_NIXOS_PATH_LEN + 1)).is_err());
    }

    #[test]
    fn deserialization_validates() {
        let ok: NixosPath = serde_json::from_str("\"flake.nix\"").unwrap();
        assert_eq!(ok.as_str(), "flake.nix");
        assert!(serde_json::from_str::<NixosPath>("\"../flake.nix\"").is_err());
    }
}
