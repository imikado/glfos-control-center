//! Fonctionnalité `local` du panneau `network-shares` (§4.8) : partages du
//! serveur Samba (accès invité, comptes choisis ou compte dédié, lecture
//! seule ou écriture).
//!
//! - `domain/` : entités, validation, comptes dédiés, **sans E/S** ;
//! - `infrastructure/` : écriture et lecture de `samba-server.nix`.
//!
//! Les mots de passe des comptes dédiés ne vivent qu'en mémoire (`secrecy`),
//! jamais dans `settings.json`, un `.nix`, un journal ni un `Debug`.

pub mod domain;
pub mod infrastructure;

use std::collections::{BTreeMap, BTreeSet};

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};
use secrecy::{ExposeSecret, SecretString};

use crate::shared::SambaUser;
use domain::{LocalSettings, LocalShare};

/// Section de `settings.json` de la fonctionnalité.
pub const SECTION: &str = "local";

/// Longueur maximale d'un mot de passe Samba.
const MAX_PASSWORD: usize = 256;

/// État de la fonctionnalité : réglages chargés et courants (`None` tant que
/// le panneau n'est pas chargé, ou s'il est en `Degraded`), mots de passe en
/// attente et comptes déjà présents sur le système.
#[derive(Debug, Default)]
pub struct Local {
    loaded: Option<LocalSettings>,
    current: Option<LocalSettings>,
    /// Mots de passe à poser avec la reconstruction, par compte.
    passwords: BTreeMap<String, SecretString>,
    /// Comptes du système (`/etc/passwd`), pour refuser un compte dédié qui existe déjà.
    system_accounts: BTreeSet<String>,
}

fn password_problem(password: &SecretString) -> Option<&'static str> {
    let text = password.expose_secret();
    if text.is_empty() {
        Some("A password is required for a new account")
    } else if text.contains(['\n', '\r']) {
        Some("The password cannot contain a line break")
    } else if text.len() > MAX_PASSWORD {
        Some("The password is too long")
    } else {
        None
    }
}

impl Local {
    /// Réglages courants.
    pub fn settings(&self) -> Option<&LocalSettings> {
        self.current.as_ref()
    }

    /// Partages courants.
    pub fn items(&self) -> &[LocalShare] {
        self.current.as_ref().map_or(&[], |s| s.items.as_slice())
    }

    /// Partages tels que chargés.
    pub fn loaded_items(&self) -> &[LocalShare] {
        self.loaded.as_ref().map_or(&[], |s| s.items.as_slice())
    }

    /// Comptes du système (lus au chargement, hors du thread GTK).
    pub fn set_system_accounts(&mut self, names: impl IntoIterator<Item = String>) {
        self.system_accounts = names.into_iter().collect();
    }

    /// Comptes dédiés présents dans la dernière configuration enregistrée.
    pub fn saved_accounts(&self) -> Vec<&SambaUser> {
        self.loaded_items()
            .iter()
            .filter_map(LocalShare::dedicated_account)
            .collect()
    }

    /// Un nom de compte dédié est-il utilisable pour le partage `ignoring` ?
    /// Exclusif à un partage, et pas un compte système existant, sauf les
    /// comptes déjà gérés par le panneau (qui existent, c'est attendu).
    pub fn is_account_available(&self, name: &str, ignoring: Option<&str>) -> bool {
        let used = self.items().iter().any(|s| {
            Some(s.name.as_str()) != ignoring
                && s.dedicated_account().is_some_and(|a| a.as_str() == name)
        });
        if used {
            return false;
        }
        if self.saved_accounts().iter().any(|a| a.as_str() == name) {
            return true;
        }
        !self.system_accounts.contains(name)
    }

    fn check_account(
        &self,
        share: &LocalShare,
        password: Option<&SecretString>,
        ignoring: Option<&str>,
    ) -> Result<(), ValidationError> {
        let Some(account) = share.dedicated_account() else {
            return Ok(());
        };
        if !self.is_account_available(account.as_str(), ignoring) {
            return Err(ValidationError::new("This account name is already used"));
        }
        let known = self.saved_accounts().contains(&account);
        let has_pending = self.passwords.contains_key(account.as_str());
        match password {
            Some(password) => {
                if let Some(problem) = password_problem(password) {
                    return Err(ValidationError::new(problem));
                }
            }
            None if !known && !has_pending => {
                return Err(ValidationError::new(
                    "A password is required for a new account",
                ));
            }
            None => {}
        }
        Ok(())
    }

    fn store_password(&mut self, share: &LocalShare, password: Option<SecretString>) {
        if let (Some(account), Some(password)) = (share.dedicated_account(), password) {
            self.passwords.insert(account.as_str().to_owned(), password);
        }
    }

    /// Cas d'usage : ajoute un partage ; `password` est celui du compte dédié.
    pub fn add(
        &mut self,
        share: LocalShare,
        password: Option<SecretString>,
    ) -> Result<usize, ValidationError> {
        let Some(current) = &self.current else {
            return Err(ValidationError::new("The panel is not loaded"));
        };
        domain::validate_against(&share, &current.items)?;
        self.check_account(&share, password.as_ref(), None)?;
        self.store_password(&share, password);
        if let Some(current) = &mut self.current {
            current.items.push(share);
            return Ok(current.items.len() - 1);
        }
        Ok(0)
    }

    /// Cas d'usage : remplace le partage d'indice `index`. Mot de passe vide
    /// (`None`) : le compte garde son mot de passe actuel.
    pub fn update(
        &mut self,
        index: usize,
        share: LocalShare,
        password: Option<SecretString>,
    ) -> Result<(), ValidationError> {
        let Some(current) = &self.current else {
            return Err(ValidationError::new("The panel is not loaded"));
        };
        let Some(old) = current.items.get(index) else {
            return Err(ValidationError::new("The share does not exist"));
        };
        let old_name = old.name.clone();
        let others: Vec<LocalShare> = current
            .items
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, s)| s.clone())
            .collect();
        domain::validate_against(&share, &others)?;
        self.check_account(&share, password.as_ref(), Some(&old_name))?;
        self.store_password(&share, password);
        if let Some(current) = &mut self.current {
            current.items[index] = share;
        }
        self.forget_unused_passwords();
        Ok(())
    }

    /// Cas d'usage : supprime le partage d'indice `index`.
    pub fn remove(&mut self, index: usize) -> Option<LocalShare> {
        let current = self.current.as_mut()?;
        let removed = (index < current.items.len()).then(|| current.items.remove(index));
        self.forget_unused_passwords();
        removed
    }

    fn forget_unused_passwords(&mut self) {
        let in_use: Vec<String> = self
            .items()
            .iter()
            .filter_map(|s| s.dedicated_account().map(|a| a.as_str().to_owned()))
            .collect();
        self.passwords.retain(|user, _| in_use.contains(user));
    }

    /// Remplace les partages (reprise d'un `.nix` modifié à la main, migration).
    pub fn replace_loaded(&mut self, items: Vec<LocalShare>) {
        let settings = LocalSettings { items };
        self.loaded = Some(settings.clone());
        self.current = Some(settings);
        self.passwords.clear();
    }

    /// Comptes dont le mot de passe doit être posé avec la reconstruction.
    pub fn passwords_to_set(&self) -> Vec<(&str, &SecretString)> {
        self.passwords
            .iter()
            .map(|(user, password)| (user.as_str(), password))
            .collect()
    }

    /// Comptes qui ne servent plus.
    pub fn accounts_to_remove(&self) -> Vec<SambaUser> {
        domain::accounts_to_remove(self.loaded_items(), self.items())
    }
}

impl crate::Feature for Local {
    fn name(&self) -> &'static str {
        SECTION
    }

    fn load(&mut self, section: Option<&serde_json::Value>) -> Result<(), String> {
        let settings = match section {
            None => LocalSettings::default(),
            Some(value) => serde_json::from_value(value.clone()).map_err(|e| e.to_string())?,
        };
        self.loaded = Some(settings.clone());
        self.current = Some(settings);
        self.passwords.clear();
        Ok(())
    }

    fn unload(&mut self) {
        let accounts = std::mem::take(&mut self.system_accounts);
        *self = Self::default();
        self.system_accounts = accounts;
    }

    fn save(&self) -> Result<serde_json::Value, String> {
        let settings = self.current.clone().unwrap_or_default();
        serde_json::to_value(settings).map_err(|e| e.to_string())
    }

    fn has_pending_changes(&self) -> bool {
        self.current != self.loaded || !self.passwords.is_empty()
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let (Some(loaded), Some(current)) = (&self.loaded, &self.current) else {
            return vec![];
        };
        let mut out = Vec::new();
        for share in &current.items {
            let label =
                |kind| ChangeDescription::templated(kind, "Local share {0}", [share.name.as_str()]);
            match loaded.items.iter().find(|l| l.name == share.name) {
                None => out.push(label(ChangeKind::Added)),
                Some(old) if old != share => {
                    out.push(label(ChangeKind::Modified));
                }
                Some(_) => {
                    let changed = share
                        .dedicated_account()
                        .is_some_and(|a| self.passwords.contains_key(a.as_str()));
                    if changed {
                        out.push(ChangeDescription::templated(
                            ChangeKind::Modified,
                            "Local share {0} (new password)",
                            [share.name.as_str()],
                        ));
                    }
                }
            }
        }
        for old in &loaded.items {
            if !current.items.iter().any(|c| c.name == old.name) {
                out.push(ChangeDescription::templated(
                    ChangeKind::Removed,
                    "Local share {0}",
                    [old.name.as_str()],
                ));
            }
        }
        out.into_iter().map(|c| c.in_feature(SECTION)).collect()
    }

    fn validate(&self) -> Vec<ValidationError> {
        let Some(current) = &self.current else {
            return vec![];
        };
        let mut errors = Vec::new();
        for (index, share) in current.items.iter().enumerate() {
            let name = &share.name;
            for problem in domain::problems(share) {
                errors.push(
                    ValidationError::new(format!("{name}: {problem}")).at(SECTION, name.clone()),
                );
            }
            if current.items[..index]
                .iter()
                .any(|o| o.name.eq_ignore_ascii_case(name))
            {
                errors.push(
                    ValidationError::new(format!("{name}: another share already has this name"))
                        .at(SECTION, name.clone()),
                );
            }
            if let Some(account) = share.dedicated_account() {
                let known = self.saved_accounts().contains(&account);
                if !known && !self.passwords.contains_key(account.as_str()) {
                    errors.push(
                        ValidationError::new(format!(
                            "{name}: a password is required for a new account"
                        ))
                        .at(SECTION, name.clone()),
                    );
                }
            }
        }
        errors
    }

    fn discard(&mut self) {
        self.current = self.loaded.clone();
        self.passwords.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Feature;
    use domain::Access;

    fn secret(text: &str) -> SecretString {
        SecretString::from(text.to_owned())
    }

    fn dedicated(name: &str, account: &str) -> LocalShare {
        LocalShare::new(
            name,
            "/srv/docs",
            Access::Dedicated {
                account: SambaUser::new(account).unwrap(),
            },
        )
    }

    fn loaded_with(existing: &[&str]) -> Local {
        let mut local = Local::default();
        local
            .load(Some(&serde_json::json!({ "items": [dedicated("Docs", "docshare"), LocalShare::new("Family", "/srv/f", Access::Users { users: vec!["alice".into()] })] })))
            .unwrap();
        local.set_system_accounts(
            existing
                .iter()
                .map(|s| (*s).to_owned())
                .chain(["docshare".to_owned()]),
        );
        local
    }

    #[test]
    fn load_detects_the_dedicated_account() {
        let local = loaded_with(&[]);
        assert_eq!(
            local.items()[0].dedicated_account().map(SambaUser::as_str),
            Some("docshare")
        );
        assert!(local.items()[1].dedicated_account().is_none());
        assert!(!local.has_pending_changes());
    }

    #[test]
    fn account_availability() {
        let local = loaded_with(&["alice"]);
        assert!(local.is_account_available("newshare", None));
        // Compte déjà géré par le panneau : attendu sur le système.
        assert!(local.is_account_available("docshare", Some("Docs")));
        // Exclusif à un partage.
        assert!(!local.is_account_available("docshare", Some("Other")));
        // Compte système existant.
        assert!(!local.is_account_available("alice", None));
    }

    #[test]
    fn a_new_account_needs_a_valid_password() {
        let mut local = loaded_with(&[]);
        assert!(local.add(dedicated("Jeux", "jeux"), None).is_err());
        assert!(local
            .add(dedicated("Jeux", "jeux"), Some(secret("")))
            .is_err());
        assert!(local
            .add(dedicated("Jeux", "jeux"), Some(secret("a\nb")))
            .is_err());
        local
            .add(dedicated("Jeux", "jeux"), Some(secret("pw")))
            .unwrap();
        assert_eq!(local.passwords_to_set().len(), 1);
        assert!(local.has_pending_changes());
        assert!(local.validate().is_empty());
        // Le mot de passe n'apparaît ni dans la sauvegarde ni dans Debug.
        let saved = local.save().unwrap().to_string();
        assert!(!saved.contains("pw\""));
        assert!(!format!("{local:?}").contains("\"pw\""));
    }

    #[test]
    fn editing_without_a_password_keeps_the_current_one() {
        let mut local = loaded_with(&[]);
        let mut docs = local.items()[0].clone();
        docs.comment = "new".into();
        local.update(0, docs, None).unwrap();
        assert!(local.passwords_to_set().is_empty());
        // Renommer le compte exige un mot de passe.
        let renamed = dedicated("Docs", "other");
        assert!(local.update(0, renamed.clone(), None).is_err());
        local.update(0, renamed, Some(secret("pw"))).unwrap();
        let removed = local.accounts_to_remove();
        assert_eq!(
            removed.iter().map(SambaUser::as_str).collect::<Vec<_>>(),
            ["docshare"]
        );
    }

    #[test]
    fn removing_the_share_forgets_its_password_and_removes_the_account() {
        let mut local = loaded_with(&[]);
        local
            .add(dedicated("Jeux", "jeux"), Some(secret("pw")))
            .unwrap();
        local.remove(2);
        assert!(local.passwords_to_set().is_empty());
        local.remove(0);
        assert_eq!(local.accounts_to_remove().len(), 1);
        local.discard();
        assert!(!local.has_pending_changes());
        assert_eq!(local.items().len(), 2);
    }

    #[test]
    fn summary_mentions_each_change() {
        let mut local = loaded_with(&[]);
        local
            .add(LocalShare::new("New", "/srv/n", Access::Guest), None)
            .unwrap();
        local.remove(1);
        let kinds: Vec<_> = local.pending_summary().iter().map(|c| c.kind).collect();
        assert!(kinds.contains(&ChangeKind::Added) && kinds.contains(&ChangeKind::Removed));
    }
}
