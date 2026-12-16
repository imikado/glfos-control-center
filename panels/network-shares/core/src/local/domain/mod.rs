//! Domaine de la fonctionnalité `local` : partages Samba du poste (serveur),
//! modes d'accès, comptes dédiés. **Sans E/S** (§4.1, §4.8).
//!
//! Porté de `local_share_domain.py` et `local_share.py` de glfos-nix-samba.

use glfos_panel_api::ValidationError;
use serde::{Deserialize, Serialize};

use crate::shared::SambaUser;

/// Qui peut se connecter au partage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Access {
    /// Invité : aucune authentification (`guest ok` + `guest only`).
    Guest,
    /// Comptes du système choisis (`valid users`), chacun avec son mot de
    /// passe Samba (`smbpasswd -a`, hors de ce panneau).
    Users {
        /// Comptes autorisés.
        users: Vec<String>,
    },
    /// Compte créé pour ce seul partage (utilisateur système sans connexion).
    Dedicated {
        /// Nom du compte.
        account: SambaUser,
    },
}

/// Un partage du serveur Samba.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalShare {
    /// Nom du partage (section de `smb.conf`).
    pub name: String,
    /// Dossier partagé, absolu.
    pub path: String,
    /// Commentaire affiché aux clients.
    #[serde(default)]
    pub comment: String,
    /// Mode d'accès.
    pub access: Access,
    /// Lecture seule.
    #[serde(default = "default_true")]
    pub read_only: bool,
    /// Compte Unix qui accède aux fichiers (propriétaire du dossier) : requis
    /// par le compte dédié et par l'accès invité, qui ne peuvent pas entrer
    /// dans un dossier personnel (`nobody`).
    #[serde(default)]
    pub force_user: String,
}

fn default_true() -> bool {
    true
}

impl LocalShare {
    /// Partage en lecture seule, accès par comptes à choisir.
    pub fn new(name: impl Into<String>, path: impl Into<String>, access: Access) -> Self {
        LocalShare {
            name: name.into(),
            path: path.into(),
            comment: String::new(),
            access,
            read_only: true,
            force_user: String::new(),
        }
    }

    /// Compte dédié, s'il y en a un.
    pub fn dedicated_account(&self) -> Option<&SambaUser> {
        match &self.access {
            Access::Dedicated { account } => Some(account),
            _ => None,
        }
    }

    /// Le partage s'ouvre sous le compte Unix `force_user` (invité ou compte dédié).
    pub fn uses_force_user(&self) -> bool {
        matches!(self.access, Access::Guest | Access::Dedicated { .. })
    }

    /// Options `smb.conf` du partage, dans l'ordre d'écriture (`get_nixcontent`).
    pub fn settings(&self) -> Vec<(&'static str, String)> {
        let yes = |b: bool| if b { "yes" } else { "no" }.to_owned();
        let guest = matches!(self.access, Access::Guest);
        let mut out = vec![
            ("path", self.path.clone()),
            ("browseable", "yes".to_owned()),
            ("read only", yes(self.read_only)),
            ("guest ok", yes(guest)),
        ];
        if !self.comment.is_empty() {
            out.push(("comment", self.comment.clone()));
        }
        if guest {
            // Tout le monde entre en invité, même un client qui envoie son identifiant.
            out.push(("guest only", "yes".to_owned()));
        }
        if self.uses_force_user() && !self.force_user.is_empty() {
            out.push(("force user", self.force_user.clone()));
        }
        match &self.access {
            Access::Dedicated { account } => out.push(("valid users", account.as_str().to_owned())),
            Access::Users { users } if !users.is_empty() => {
                out.push(("valid users", users.join(" ")));
            }
            _ => {}
        }
        out
    }
}

/// Réglages de la fonctionnalité (sa section de `settings.json`). Les mots de
/// passe n'y sont jamais : ils ne vivent qu'en mémoire (`Local`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalSettings {
    /// Partages, dans l'ordre d'affichage.
    #[serde(default)]
    pub items: Vec<LocalShare>,
}

/// Noms de sections que `smb.conf` réserve.
const RESERVED_NAMES: [&str; 4] = ["global", "homes", "printers", "print$"];

fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

/// Problèmes d'un partage, hors comparaison avec les autres.
pub fn problems(share: &LocalShare) -> Vec<&'static str> {
    let mut out = Vec::new();
    let name_ok = !share.name.is_empty()
        && share
            .name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '.' | '-'));
    if !name_ok {
        out.push("The share name may only contain letters, digits, spaces, \".\", \"-\" and \"_\"");
    } else if RESERVED_NAMES.contains(&share.name.to_ascii_lowercase().as_str())
        || share.name.trim() != share.name
    {
        out.push("This share name is reserved or starts or ends with a space");
    }
    if !share.path.starts_with('/') || has_control(&share.path) {
        out.push("The shared folder must be an absolute path");
    }
    if has_control(&share.comment) {
        out.push("The comment cannot contain a line break");
    }
    if share
        .force_user
        .chars()
        .any(|c| c.is_whitespace() || c.is_control())
    {
        out.push("The folder owner is not valid");
    }
    if let Access::Users { users } = &share.access {
        if users.is_empty() {
            out.push("Choose at least one user");
        }
        if users
            .iter()
            .any(|u| u.is_empty() || u.chars().any(|c| c.is_whitespace() || c.is_control()))
        {
            out.push("A user name is not valid");
        }
    }
    out
}

/// Problème du formulaire en mode « compte dédié » : nom du compte, mots de
/// passe identiques, sans caractère de contrôle, 256 octets au plus. Un mot de
/// passe vide laisse le mot de passe actuel (BUG-QA-01-004).
pub fn dedicated_problem(account: &str, password: &str, confirm: &str) -> Option<&'static str> {
    if SambaUser::new(account).is_err() {
        Some("The account name is not valid")
    } else if password != confirm {
        Some("The passwords do not match")
    } else if has_control(password) || password.len() > crate::privileged::PASSWORD_MAX {
        Some("The password is not valid")
    } else {
        None
    }
}

/// Valide un partage face aux autres : règles de [`problems`], nom unique, et
/// compte dédié exclusif à un partage.
pub fn validate_against(share: &LocalShare, others: &[LocalShare]) -> Result<(), ValidationError> {
    if let Some(problem) = problems(share).first() {
        return Err(ValidationError::new(*problem));
    }
    if others
        .iter()
        .any(|o| o.name.eq_ignore_ascii_case(&share.name))
    {
        return Err(ValidationError::new("Another share already has this name"));
    }
    if let Some(account) = share.dedicated_account() {
        if others
            .iter()
            .any(|o| o.dedicated_account() == Some(account))
        {
            return Err(ValidationError::new("This account name is already used"));
        }
    }
    Ok(())
}

/// Opérations sur les comptes Samba à lancer avec la reconstruction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountChanges {
    /// Comptes qui ne servent plus : leur entrée Samba est supprimée.
    pub remove: Vec<SambaUser>,
    /// Comptes dont le mot de passe doit être posé.
    pub set_password: Vec<SambaUser>,
}

/// Comptes à retirer : ceux du dernier état enregistré qui ne sont plus utilisés.
pub fn accounts_to_remove(saved: &[LocalShare], current: &[LocalShare]) -> Vec<SambaUser> {
    let in_use: Vec<&SambaUser> = current
        .iter()
        .filter_map(LocalShare::dedicated_account)
        .collect();
    let mut out: Vec<SambaUser> = Vec::new();
    for account in saved.iter().filter_map(LocalShare::dedicated_account) {
        if !in_use.contains(&account) && !out.contains(account) {
            out.push(account.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dedicated(name: &str, account: &str) -> LocalShare {
        let mut s = LocalShare::new(
            name,
            "/srv/docs",
            Access::Dedicated {
                account: SambaUser::new(account).unwrap(),
            },
        );
        s.force_user = "alice".into();
        s
    }

    fn get<'a>(settings: &'a [(&'static str, String)], key: &str) -> Option<&'a str> {
        settings
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn dedicated_account_settings() {
        let s = dedicated("Docs", "docshare").settings();
        assert_eq!(get(&s, "valid users"), Some("docshare"));
        assert_eq!(get(&s, "force user"), Some("alice"));
        assert_eq!(get(&s, "guest ok"), Some("no"));
        assert_eq!(get(&s, "guest only"), None);
    }

    #[test]
    fn guest_settings_use_the_folder_owner() {
        let mut s = LocalShare::new("Public", "/srv/public", Access::Guest);
        s.force_user = "alice".into();
        s.read_only = false;
        let s = s.settings();
        assert_eq!(get(&s, "guest ok"), Some("yes"));
        assert_eq!(get(&s, "guest only"), Some("yes"));
        assert_eq!(get(&s, "force user"), Some("alice"));
        assert_eq!(get(&s, "read only"), Some("no"));
        assert_eq!(get(&s, "valid users"), None);
    }

    #[test]
    fn specific_users_have_no_force_user() {
        let mut s = LocalShare::new(
            "Family",
            "/srv/family",
            Access::Users {
                users: vec!["alice".into(), "bob".into()],
            },
        );
        s.force_user = "ignored".into();
        let s = s.settings();
        assert_eq!(get(&s, "valid users"), Some("alice bob"));
        assert_eq!(get(&s, "force user"), None);
    }

    #[test]
    fn share_validation() {
        assert!(problems(&dedicated("Docs", "docshare")).is_empty());
        for bad in ["", "a/b", "é", "global", "Global", " x"] {
            let s = LocalShare::new(bad, "/srv/x", Access::Guest);
            assert!(!problems(&s).is_empty(), "{bad:?}");
        }
        let s = LocalShare::new("ok", "relative", Access::Guest);
        assert!(!problems(&s).is_empty());
        let s = LocalShare::new("ok", "/srv", Access::Users { users: vec![] });
        assert!(!problems(&s).is_empty());
    }

    #[test]
    fn names_and_accounts_are_unique() {
        let a = dedicated("Docs", "docshare");
        assert!(validate_against(&dedicated("docs", "other"), std::slice::from_ref(&a)).is_err());
        assert!(
            validate_against(&dedicated("Other", "docshare"), std::slice::from_ref(&a)).is_err()
        );
        assert!(validate_against(&dedicated("Other", "other"), &[a]).is_ok());
    }

    #[test]
    fn removed_accounts_are_those_no_longer_used() {
        let saved = vec![
            dedicated("Docs", "docshare"),
            dedicated("Jeux", "jeux"),
            LocalShare::new("Pub", "/srv/p", Access::Guest),
        ];
        let current = vec![
            dedicated("Docs", "docshare"),
            LocalShare::new("Pub", "/srv/p", Access::Guest),
        ];
        let removed = accounts_to_remove(&saved, &current);
        assert_eq!(removed, vec![SambaUser::new("jeux").unwrap()]);
        assert!(accounts_to_remove(&saved, &saved).is_empty());
    }

    #[test]
    fn serde_forms() {
        let json = serde_json::to_value(dedicated("Docs", "docshare")).unwrap();
        assert_eq!(json["access"]["mode"], "dedicated");
        assert_eq!(json["access"]["account"], "docshare");
        assert!(serde_json::from_value::<LocalShare>(
            serde_json::json!({"name":"x","path":"/x","access":{"mode":"dedicated","account":"Bad"}})
        )
        .is_err());
    }
}

#[cfg(test)]
mod regressions {
    use super::*;

    /// BUG-QA-01-004 : en mode compte dédié, le message porte sur le compte
    /// ou les mots de passe, jamais sur « Choose at least one user ».
    #[test]
    fn dedicated_mode_reports_the_account_and_password_problems() {
        assert_eq!(
            dedicated_problem("", "", ""),
            Some("The account name is not valid")
        );
        assert_eq!(
            dedicated_problem("Mon Share", "abc", "abd"),
            Some("The account name is not valid")
        );
        assert_eq!(
            dedicated_problem("docs", "abc", "abd"),
            Some("The passwords do not match")
        );
        assert_eq!(
            dedicated_problem("docs", "a\0b", "a\0b"),
            Some("The password is not valid")
        );
        assert_eq!(dedicated_problem("docs", "", ""), None);
        // Le formulaire lit un accès neutre pour un nom invalide.
        assert!(problems(&LocalShare::new("Docs", "/srv/d", Access::Guest)).is_empty());
    }
}
