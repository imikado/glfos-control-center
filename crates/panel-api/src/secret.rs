//! Secrets (mots de passe) transmis au helper (spec §5.2, §8.1).
//!
//! Un secret n'apparaît **jamais** dans le plan JSON, les journaux, les
//! événements, les panics ni `last-apply.json` : seul son identifiant y figure.
//! Les valeurs sont des [`SecretString`] (`secrecy`) : pas de `Debug` ni de
//! `Display` en clair, mémoire effacée (`zeroize`) à la libération.

use std::collections::BTreeMap;
use std::fmt;

use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};

/// Identifiant d'un secret, référencé par les actions d'un panneau
/// (ex. `{"type": "set_samba_password", "user": "bob", "secret": "samba:bob"}`).
///
/// Forme : `[a-z0-9][a-z0-9:._-]*`, 64 caractères au plus. Il ne doit rien
/// contenir de secret lui-même.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SecretId(String);

impl SecretId {
    /// Longueur maximale.
    pub const MAX_LEN: usize = 64;

    /// Construit un identifiant après vérification de sa forme.
    pub fn new(id: impl Into<String>) -> Result<Self, String> {
        let id = id.into();
        let valid = !id.is_empty()
            && id.len() <= Self::MAX_LEN
            && id
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && id.bytes().all(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b':' | b'.' | b'_' | b'-')
            });
        if valid {
            Ok(SecretId(id))
        } else {
            Err(format!("invalid secret id {id:?}"))
        }
    }

    /// Identifiant sous forme de texte.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SecretId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for SecretId {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        SecretId::new(value)
    }
}

impl From<SecretId> for String {
    fn from(value: SecretId) -> Self {
        value.0
    }
}

/// Un secret et son identifiant. `Debug` n'affiche que l'identifiant.
pub struct Secret {
    id: SecretId,
    value: SecretString,
}

impl Secret {
    /// Associe une valeur à un identifiant.
    pub fn new(id: SecretId, value: SecretString) -> Self {
        Secret { id, value }
    }

    /// Identifiant du secret.
    pub fn id(&self) -> &SecretId {
        &self.id
    }

    /// Valeur du secret (à exposer le plus tard possible, jamais à journaliser).
    pub fn value(&self) -> &SecretString {
        &self.value
    }
}

impl Clone for Secret {
    fn clone(&self) -> Self {
        Secret {
            id: self.id.clone(),
            value: SecretString::from(self.value.expose_secret().to_owned()),
        }
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Secret")
            .field("id", &self.id)
            .field("value", &"[REDACTED]")
            .finish()
    }
}

/// Secrets reçus par le helper sur son entrée standard, à la suite du plan,
/// et confiés aux [`PrivilegedHandler`](crate::PrivilegedHandler) (§4.3).
///
/// `Debug` n'affiche que les identifiants.
#[derive(Default)]
pub struct SecretStore {
    secrets: BTreeMap<SecretId, SecretString>,
}

impl SecretStore {
    /// Magasin vide.
    pub fn new() -> Self {
        SecretStore::default()
    }

    /// Ajoute un secret. Renvoie `false` (sans rien remplacer) si l'identifiant
    /// existe déjà : un doublon est une erreur de protocole.
    pub fn insert(&mut self, secret: Secret) -> bool {
        if self.secrets.contains_key(&secret.id) {
            return false;
        }
        self.secrets.insert(secret.id, secret.value);
        true
    }

    /// Valeur d'un secret, s'il a été transmis.
    pub fn get(&self, id: &SecretId) -> Option<&SecretString> {
        self.secrets.get(id)
    }

    /// Identifiants présents (ordre stable).
    pub fn ids(&self) -> impl Iterator<Item = &SecretId> {
        self.secrets.keys()
    }

    /// Nombre de secrets.
    pub fn len(&self) -> usize {
        self.secrets.len()
    }

    /// Vrai si aucun secret.
    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
    }
}

impl FromIterator<Secret> for SecretStore {
    /// Construit un magasin ; en cas de doublon, le premier secret est gardé.
    fn from_iter<T: IntoIterator<Item = Secret>>(iter: T) -> Self {
        let mut store = SecretStore::new();
        for secret in iter {
            store.insert(secret);
        }
        store
    }
}

impl fmt::Debug for SecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretStore")
            .field("ids", &self.secrets.keys().collect::<Vec<_>>())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_ids() {
        assert!(SecretId::new("samba:bob").is_ok());
        assert!(SecretId::new("user.alice_2-x").is_ok());
        assert!(SecretId::new("").is_err());
        assert!(SecretId::new(":x").is_err());
        assert!(SecretId::new("Bob").is_err());
        assert!(SecretId::new("a b").is_err());
        assert!(SecretId::new("a".repeat(65)).is_err());
    }

    #[test]
    fn debug_never_shows_values() {
        let secret = Secret::new(
            SecretId::new("samba:bob").unwrap(),
            SecretString::from("hunter2".to_owned()),
        );
        assert!(!format!("{secret:?}").contains("hunter2"));
        let store: SecretStore = [secret.clone()].into_iter().collect();
        let debug = format!("{store:?}");
        assert!(debug.contains("samba:bob"));
        assert!(!debug.contains("hunter2"));
        assert_eq!(
            store
                .get(&SecretId::new("samba:bob").unwrap())
                .map(|s| s.expose_secret().to_owned()),
            Some("hunter2".to_owned())
        );
    }

    #[test]
    fn duplicates_are_refused() {
        let id = SecretId::new("x").unwrap();
        let mut store = SecretStore::new();
        assert!(store.insert(Secret::new(id.clone(), SecretString::from("a".to_owned()))));
        assert!(!store.insert(Secret::new(id.clone(), SecretString::from("b".to_owned()))));
        assert_eq!(store.get(&id).map(|s| s.expose_secret()), Some("a"));
    }
}
