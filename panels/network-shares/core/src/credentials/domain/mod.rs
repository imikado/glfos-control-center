//! Domaine de la fonctionnalité `credentials` : création d'un fichier
//! d'identifiants cifs (`0600`, `/etc/samba/credentials/`). **Sans E/S.**
//!
//! Un chemin sous `/etc/nixos` est refusé (copié dans le store, §2.5) : le
//! nom du fichier est un nom simple, le dossier est imposé.

use secrecy::{ExposeSecret, SecretString};

use crate::shared::CREDENTIALS_DIR;

/// Pourquoi un nom de fichier est refusé (`None` : accepté).
pub fn name_problem(name: &str) -> Option<&'static str> {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    let rest_ok = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if first_ok && rest_ok && name.len() <= 100 {
        None
    } else {
        Some("The file name may only contain letters, digits, \".\", \"-\" and \"_\"")
    }
}

/// Demande de création d'un fichier d'identifiants.
pub struct CredentialsRequest {
    /// Nom du fichier, sans dossier.
    pub name: String,
    /// Nom d'utilisateur.
    pub username: String,
    /// Domaine (facultatif).
    pub domain: String,
    /// Mot de passe : jamais journalisé.
    pub password: SecretString,
}

impl std::fmt::Debug for CredentialsRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CredentialsRequest")
            .field("name", &self.name)
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

impl CredentialsRequest {
    /// Chemin complet du fichier créé.
    pub fn path(&self) -> String {
        format!("{CREDENTIALS_DIR}/{}", self.name)
    }

    /// Problèmes de la demande (msgids).
    pub fn problems(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        out.extend(name_problem(&self.name));
        if self.username.trim().is_empty() || self.username.chars().any(char::is_control) {
            out.push("A user name is required");
        }
        if self.domain.chars().any(char::is_control) {
            out.push("The domain cannot contain a line break");
        }
        let pw = self.password.expose_secret();
        if pw.is_empty() {
            out.push("A password is required");
        } else if pw.contains(['\n', '\r']) {
            out.push("The password cannot contain a line break");
        }
        out
    }
}

/// Échec de l'écriture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialsError {
    /// Authentification refusée ou annulée.
    Cancelled,
    /// Autre échec, message à montrer.
    Failed(String),
}

/// Port : écrit un fichier d'identifiants avec les droits root.
pub trait CredentialsStore: Send + Sync {
    /// Crée ou remplace le fichier.
    fn write(&self, request: &CredentialsRequest) -> Result<(), CredentialsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(name: &str, user: &str, pw: &str) -> CredentialsRequest {
        CredentialsRequest {
            name: name.into(),
            username: user.into(),
            domain: String::new(),
            password: SecretString::from(pw.to_owned()),
        }
    }

    #[test]
    fn names_are_simple_file_names() {
        for good in ["nas", "smb-credentials", "a.b_c"] {
            assert_eq!(name_problem(good), None, "{good}");
        }
        for bad in ["", "../x", "a/b", "/etc/nixos/x", ".hidden", "a b", "é"] {
            assert!(name_problem(bad).is_some(), "{bad}");
        }
    }

    #[test]
    fn request_validation_and_debug() {
        assert!(request("nas", "alice", "pw").problems().is_empty());
        assert_eq!(request("nas", "", "").problems().len(), 2);
        assert!(!request("nas", "a", "a\nb").problems().is_empty());
        assert!(!format!("{:?}", request("nas", "a", "topsecret")).contains("topsecret"));
        assert_eq!(
            request("nas", "a", "p").path(),
            "/etc/samba/credentials/nas"
        );
    }
}
