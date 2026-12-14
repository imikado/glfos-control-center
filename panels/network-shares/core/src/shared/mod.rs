//! Types et règles communes aux fonctionnalités du panneau (§4.8) : noms de
//! fichiers, comptes Samba, fichiers d'identifiants. Aucune E/S.

use serde::{Deserialize, Serialize};

/// Module du client CIFS (montages + prérequis), dans le dossier du panneau.
pub const CLIENT_FILE: &str = "samba.nix";
/// Module du serveur Samba (partages locaux, comptes dédiés).
pub const SERVER_FILE: &str = "samba-server.nix";
/// Dossier des fichiers d'identifiants créés par le panneau (`0700`, fichiers `0600`).
pub const CREDENTIALS_DIR: &str = "/etc/samba/credentials";
/// Mots de passe en attente (compte créé seulement au prochain démarrage).
pub const PENDING_PASSWORDS_DIR: &str = "/var/lib/nix-samba/pending-passwords";
/// Groupe des comptes dédiés : sert à les reconnaître à la relecture.
pub const DEDICATED_GROUP: &str = "nix-samba-share";
/// Service qui applique les mots de passe en attente au démarrage.
pub const PENDING_SERVICE: &str = "nix-samba-pending-passwords";

/// Anciens fichiers de glfos-nix-samba (migration « version 0 », §4.6).
pub const LEGACY_CLIENT: &str = "customConfig/samba.nix";
/// Ancien `samba_setup.nix` (prérequis), fusionné dans [`CLIENT_FILE`].
pub const LEGACY_SETUP: &str = "customConfig/samba_setup.nix";
/// Ancien serveur.
pub const LEGACY_SERVER: &str = "customConfig/samba-server.nix";
/// `customConfig/default.nix`, d'où les anciens imports sont retirés.
pub const DEFAULT_NIX: &str = "customConfig/default.nix";
/// Imports de l'ancienne application dans `customConfig/default.nix`.
pub const LEGACY_IMPORTS: [&str; 3] = ["./samba.nix", "./samba_setup.nix", "./samba-server.nix"];

/// Compte Unix dédié à un partage : minuscules, chiffres, `-` et `_`, 32
/// caractères au plus (règle de `useradd`). Utilisé par `local` (comptes
/// dédiés) et par les actions du helper.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SambaUser(String);

impl SambaUser {
    /// Nom valide ?
    pub fn is_valid_name(name: &str) -> bool {
        let mut chars = name.chars();
        let first_ok = matches!(chars.next(), Some('a'..='z' | '_'));
        first_ok
            && name.len() <= 32
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    }

    /// Nom réservé à un compte du système (jamais un compte dédié, BUG-TEST-12-001).
    pub fn is_reserved(name: &str) -> bool {
        matches!(name, "root" | "nobody" | "nogroup" | "daemon")
            || name.starts_with("nixbld")
            || name.starts_with("systemd-")
    }

    /// Construit un compte, ou explique pourquoi le nom est refusé.
    pub fn new(name: impl Into<String>) -> Result<Self, String> {
        let name = name.into();
        if Self::is_valid_name(&name) && Self::is_reserved(&name) {
            Err("This name belongs to a system account".to_owned())
        } else if Self::is_valid_name(&name) {
            Ok(SambaUser(name))
        } else {
            Err("Account name: lowercase letters, digits, \"-\" and \"_\" only".to_owned())
        }
    }

    /// Le nom.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SambaUser {
    type Error = String;
    fn try_from(value: String) -> Result<Self, String> {
        SambaUser::new(value)
    }
}

impl From<SambaUser> for String {
    fn from(user: SambaUser) -> String {
        user.0
    }
}

/// Pourquoi un chemin de fichier d'identifiants est refusé (`None` : accepté,
/// y compris vide = pas de fichier). `/etc/nixos` est un flake de type
/// chemin, copié dans `/nix/store` donc lisible par tous : un mot de passe
/// qui y serait écrit fuiterait (§2.5). Une virgule ou un saut de ligne
/// casserait la liste d'options de montage.
pub fn credentials_path_problem(path: &str) -> Option<&'static str> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    if !path.starts_with('/') {
        return Some("The credentials file must be an absolute path");
    }
    if path.chars().any(|c| c.is_control() || c == ',') {
        return Some("The credentials file path cannot contain a comma or a line break");
    }
    if path.split('/').any(|part| part == "..") {
        return Some("The credentials file path cannot contain \"..\"");
    }
    let under = |dir: &str| path == dir || path.starts_with(&format!("{dir}/"));
    if under("/etc/nixos") || under("/nix/store") {
        return Some(
            "A credentials file under /etc/nixos would be copied to the Nix store, readable by everyone: use /etc/samba/credentials",
        );
    }
    None
}

/// Contenu d'un fichier d'identifiants cifs (`username=`, `password=`,
/// `domain=`), tel que le lit `mount.cifs`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CredentialsContent {
    /// Nom d'utilisateur (`username`, `user`).
    pub username: String,
    /// Mot de passe (`password`, `pass`) : jamais journalisé.
    pub password: String,
    /// Domaine (`domain`, `workgroup`).
    pub domain: String,
}

impl CredentialsContent {
    /// Lit le contenu ; les lignes inconnues et les commentaires sont ignorés.
    pub fn parse(content: &str) -> Self {
        let mut out = CredentialsContent::default();
        for line in content.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim().to_ascii_lowercase().as_str() {
                "username" | "user" => out.username = value.trim().to_owned(),
                "password" | "pass" => {
                    out.password = value.trim_end_matches(['\r', '\n']).to_owned()
                }
                "domain" | "workgroup" => out.domain = value.trim().to_owned(),
                _ => {}
            }
        }
        out
    }
}

impl std::fmt::Debug for CredentialsContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CredentialsContent({:?}, ..)", self.username)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_names() {
        for good in ["docshare", "_x", "a-b_c9", "a"] {
            assert!(SambaUser::is_valid_name(good), "{good}");
        }
        for bad in ["", "Docs", "9a", "-a", "a b", "é", &"a".repeat(33)] {
            assert!(!SambaUser::is_valid_name(bad), "{bad}");
        }
        let json = serde_json::to_string(&SambaUser::new("docs").unwrap()).unwrap();
        assert_eq!(json, "\"docs\"");
        assert!(serde_json::from_str::<SambaUser>("\"Bad\"").is_err());
    }

    #[test]
    fn credentials_paths() {
        assert_eq!(credentials_path_problem(""), None);
        assert_eq!(credentials_path_problem("/etc/samba/credentials/nas"), None);
        assert_eq!(credentials_path_problem("/home/alice/.smb"), None);
        for bad in [
            "relative",
            "/etc/nixos/smb-credentials",
            "/etc/nixos",
            "/nix/store/x",
            "/a/../b",
            "/a,b",
            "/a\nb",
        ] {
            assert!(credentials_path_problem(bad).is_some(), "{bad}");
        }
        // Un dossier voisin n'est pas /etc/nixos.
        assert_eq!(credentials_path_problem("/etc/nixos-backup/x"), None);
    }

    #[test]
    fn credentials_content_aliases() {
        let c = CredentialsContent::parse(
            "user=alice\npass=p=ss word\nworkgroup=HOME\n# comment\nnonsense\n",
        );
        assert_eq!(c.username, "alice");
        assert_eq!(c.password, "p=ss word");
        assert_eq!(c.domain, "HOME");
        assert!(!format!("{c:?}").contains("ss word"));
    }
}
