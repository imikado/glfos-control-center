//! Empreinte SHA-256 d'un fichier (spec §4.5, §5.8).

use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Empreinte SHA-256 des **octets exacts** d'un fichier, en hexadécimal
/// minuscule (64 caractères).
///
/// Sert à deux choses (spec §4.5) : savoir si un `.nix` généré a été modifié à
/// la main (empreinte enregistrée dans `settings.json`), et détecter une
/// modification concurrente entre la lecture et l'application (§5.8).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Fingerprint(String);

/// Texte qui n'est pas une empreinte SHA-256 hexadécimale.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid SHA-256 fingerprint {0:?}: expected 64 lowercase hex digits")]
pub struct FingerprintError(pub String);

impl Fingerprint {
    /// Calcule l'empreinte de `bytes`. Fonction pure, sans E/S.
    pub fn of(bytes: &[u8]) -> Self {
        let digest = Sha256::digest(bytes);
        let mut hex = String::with_capacity(64);
        for byte in digest {
            hex.push_str(&format!("{byte:02x}"));
        }
        Fingerprint(hex)
    }

    /// Relit une empreinte hexadécimale (64 chiffres minuscules).
    pub fn parse(hex: &str) -> Result<Self, FingerprintError> {
        if hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            Ok(Fingerprint(hex.to_owned()))
        } else {
            Err(FingerprintError(hex.to_owned()))
        }
    }

    /// Forme hexadécimale.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for Fingerprint {
    type Error = FingerprintError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Fingerprint::parse(&value)
    }
}

impl From<Fingerprint> for String {
    fn from(value: Fingerprint) -> Self {
        value.0
    }
}

/// État attendu d'un fichier au moment de l'appliquer, tel que le panneau l'a lu.
///
/// Le helper compare cet état au fichier réel avant toute écriture ; s'il
/// diffère, **rien n'est écrit** et le plan est refusé (spec §5.8).
///
/// Forme JSON : `"absent"` ou `{"sha256": "<64 hex>"}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpectedFile {
    /// Le fichier n'existait pas à la lecture.
    Absent,
    /// Le fichier existait avec ce contenu.
    Sha256(Fingerprint),
}

impl ExpectedFile {
    /// État attendu à partir du contenu lu (`None` : fichier absent).
    pub fn from_content(content: Option<&[u8]>) -> Self {
        match content {
            None => ExpectedFile::Absent,
            Some(bytes) => ExpectedFile::Sha256(Fingerprint::of(bytes)),
        }
    }

    /// Vrai si `content` (contenu réel, `None` si absent) correspond à l'état attendu.
    pub fn matches(&self, content: Option<&[u8]>) -> bool {
        match (self, content) {
            (ExpectedFile::Absent, None) => true,
            (ExpectedFile::Sha256(expected), Some(bytes)) => *expected == Fingerprint::of(bytes),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_of_known_input() {
        assert_eq!(
            Fingerprint::of(b"abc").as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parse_rejects_bad_hex() {
        assert!(Fingerprint::parse("abc").is_err());
        assert!(Fingerprint::parse(&"A".repeat(64)).is_err());
        assert!(Fingerprint::parse(&"a".repeat(64)).is_ok());
    }

    #[test]
    fn expected_file_matches() {
        let e = ExpectedFile::from_content(Some(b"x"));
        assert!(e.matches(Some(b"x")));
        assert!(!e.matches(Some(b"y")));
        assert!(!e.matches(None));
        assert!(ExpectedFile::Absent.matches(None));
    }

    #[test]
    fn expected_file_json_shape() {
        assert_eq!(
            serde_json::to_string(&ExpectedFile::Absent).unwrap(),
            "\"absent\""
        );
        let e = ExpectedFile::from_content(Some(b"abc"));
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.starts_with("{\"sha256\":\"ba78"));
        assert_eq!(serde_json::from_str::<ExpectedFile>(&json).unwrap(), e);
    }
}
