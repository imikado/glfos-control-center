//! Domaine de la fonctionnalité `groups` : groupes proposés (liste fermée du
//! catalogue, limitée à ceux qui existent sur ce système) et groupes choisis
//! par compte. **Sans E/S** (§4.1, §4.8).
//!
//! `wheel` n'est jamais un groupe choisi : l'administration est une case du
//! compte. Un groupe qui n'est plus proposé (retiré du catalogue ou du
//! système) n'est pas écrit : le helper refuserait toute l'application.

use std::collections::{BTreeMap, BTreeSet};

use glfos_customized::accounts::{is_account_name, Accounts, ADMIN_GROUP};
use glfos_customized::AdvancedCatalog;

use crate::shared::SystemView;

/// Un groupe proposé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// Identifiant.
    pub id: String,
    /// Libellé (msgid du domaine `glf-advanced`).
    pub label: String,
}

/// État d'une case de groupe pour un compte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupState {
    /// Le compte est membre.
    pub active: bool,
    /// La case ne peut pas être changée.
    pub locked: bool,
}

/// Refus d'un choix de groupe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Compte inconnu ou verrouillé.
    Account(String),
    /// Groupe hors de la liste proposée (dont `wheel`).
    Group(String),
}

/// Groupes proposés et groupes choisis.
#[derive(Debug, Clone, Default)]
pub struct GroupsModel {
    system: SystemView,
    offered: Vec<Offered>,
    /// Groupes ajoutés par ce panneau, lus : comptes gérés et comptes
    /// existants.
    loaded: BTreeMap<String, BTreeSet<String>>,
    chosen: BTreeMap<String, BTreeSet<String>>,
    /// Comptes dont les groupes peuvent changer.
    editable: BTreeSet<String>,
    /// Comptes créés ici (lus).
    managed: BTreeSet<String>,
}

impl GroupsModel {
    /// Charge les groupes lus. `editable` : comptes dont les groupes peuvent
    /// être complétés (gérés, ou existants et déclarés à NixOS).
    pub fn load(
        &mut self,
        system: SystemView,
        catalog: &AdvancedCatalog,
        accounts: &Accounts,
        editable: BTreeSet<String>,
    ) {
        self.offered = catalog
            .accounts_entry()
            .map(|(_, setting)| {
                setting
                    .groups
                    .iter()
                    .filter(|g| system.group_exists(&g.id))
                    .map(|g| Offered {
                        id: g.id.clone(),
                        label: g.label().to_owned(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut loaded: BTreeMap<String, BTreeSet<String>> = accounts
            .managed
            .iter()
            .map(|(name, account)| (name.clone(), account.groups.clone()))
            .collect();
        for (name, groups) in &accounts.extra_groups {
            loaded.insert(name.clone(), groups.clone());
        }
        self.managed = accounts.managed.keys().cloned().collect();
        self.system = system;
        self.chosen = loaded.clone();
        self.loaded = loaded;
        self.editable = editable;
    }

    /// Oublie tout.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    /// Revient à l'état chargé.
    pub fn discard(&mut self) {
        self.chosen = self.loaded.clone();
        // Les comptes créés puis annulés ne sont plus éditables.
        self.editable
            .retain(|name| self.system.user(name).is_some() || self.loaded.contains_key(name));
    }

    /// Groupes proposés, dans l'ordre du catalogue.
    pub fn offered(&self) -> &[Offered] {
        &self.offered
    }

    fn is_offered(&self, group: &str) -> bool {
        group != ADMIN_GROUP && self.offered.iter().any(|o| o.id == group)
    }

    /// Un compte (à créer) devient éditable.
    pub fn track(&mut self, name: &str) {
        self.editable.insert(name.to_owned());
        self.chosen.entry(name.to_owned()).or_default();
    }

    /// Un compte (annulé) cesse d'être suivi.
    pub fn untrack(&mut self, name: &str) {
        if !self.loaded.contains_key(name) {
            self.editable.remove(name);
            self.chosen.remove(name);
        }
    }

    /// Groupes choisis pour un compte.
    pub fn chosen(&self, name: &str) -> BTreeSet<String> {
        self.chosen.get(name).cloned().unwrap_or_default()
    }

    /// Groupes choisis d'un compte, limités à ceux qui sont encore proposés
    /// (ceux qui seront écrits).
    pub fn writable(&self, name: &str) -> BTreeSet<String> {
        self.chosen(name)
            .into_iter()
            .filter(|g| self.is_offered(g))
            .collect()
    }

    /// Comptes concernés, avec leurs groupes à écrire.
    pub fn all_writable(&self) -> BTreeMap<String, BTreeSet<String>> {
        self.chosen
            .keys()
            .map(|name| (name.clone(), self.writable(name)))
            .collect()
    }

    /// État d'une case. `locked_account` : le compte est verrouillé (par
    /// exemple marqué pour suppression).
    pub fn state(
        &self,
        name: &str,
        group: &str,
        created: bool,
        locked_account: bool,
    ) -> GroupState {
        if created {
            return GroupState {
                active: self.chosen(name).contains(group),
                locked: false,
            };
        }
        if self.managed.contains(name) {
            return GroupState {
                active: self.chosen(name).contains(group),
                locked: locked_account,
            };
        }
        let editable = self.editable.contains(name) && !locked_account;
        let ours = self.loaded.get(name).is_some_and(|g| g.contains(group));
        // Groupe donné ailleurs (configuration.nix, autre module) : visible, pas modifiable.
        let elsewhere = !ours && self.system.groups_of(name).contains(group);
        GroupState {
            active: self.chosen(name).contains(group) || elsewhere,
            locked: elsewhere || !editable,
        }
    }

    /// Cas d'usage : coche ou décoche un groupe.
    pub fn set(&mut self, name: &str, group: &str, on: bool) -> Result<(), Refusal> {
        if !self.editable.contains(name) || !is_account_name(name) {
            return Err(Refusal::Account(name.to_owned()));
        }
        if on && !self.is_offered(group) {
            return Err(Refusal::Group(group.to_owned()));
        }
        let groups = self.chosen.entry(name.to_owned()).or_default();
        if on {
            groups.insert(group.to_owned());
        } else {
            groups.remove(group);
        }
        Ok(())
    }

    /// Cas d'usage : remplace les groupes d'un compte. Tout ou rien : un
    /// groupe refusé laisse le compte inchangé.
    pub fn set_all<'a>(
        &mut self,
        name: &str,
        groups: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), Refusal> {
        if !self.editable.contains(name) || !is_account_name(name) {
            return Err(Refusal::Account(name.to_owned()));
        }
        let groups: BTreeSet<String> = groups.into_iter().map(str::to_owned).collect();
        if let Some(bad) = groups.iter().find(|g| !self.is_offered(g)) {
            return Err(Refusal::Group(bad.clone()));
        }
        self.chosen.insert(name.to_owned(), groups);
        Ok(())
    }

    /// Les groupes choisis changent.
    pub fn changed(&self) -> bool {
        let names: BTreeSet<&String> = self.loaded.keys().chain(self.chosen.keys()).collect();
        names
            .into_iter()
            .any(|n| self.chosen(n) != self.loaded.get(n).cloned().unwrap_or_default())
    }

    /// Changements par compte : (nom, ajoutés, retirés).
    pub fn changes(&self, skip: &BTreeSet<String>) -> Vec<(String, Vec<String>, Vec<String>)> {
        let names: BTreeSet<&String> = self.loaded.keys().chain(self.chosen.keys()).collect();
        names
            .into_iter()
            .filter(|n| !skip.contains(*n))
            .filter_map(|name| {
                let now = self.chosen(name);
                let before = self.loaded.get(name).cloned().unwrap_or_default();
                let added: Vec<String> = now.difference(&before).cloned().collect();
                let removed: Vec<String> = before.difference(&now).cloned().collect();
                (!added.is_empty() || !removed.is_empty()).then(|| (name.clone(), added, removed))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use glfos_customized::accounts::ManagedAccount;

    use super::*;
    use crate::testing::system;

    fn model() -> GroupsModel {
        let (catalog, _) =
            AdvancedCatalog::parse(include_str!("../../demo/advanced.json")).unwrap();
        let mut accounts = Accounts::default();
        accounts
            .managed
            .insert("bob".into(), ManagedAccount::default());
        accounts
            .extra_groups
            .insert("glfuser".into(), ["audio".to_owned()].into());
        let mut model = GroupsModel::default();
        model.load(
            system(),
            &catalog,
            &accounts,
            ["bob", "glfuser"].iter().map(|s| (*s).to_owned()).collect(),
        );
        model
    }

    #[test]
    fn only_groups_of_the_catalog_that_exist_are_offered() {
        let ids: Vec<String> = model().offered().iter().map(|o| o.id.clone()).collect();
        // `render`, `scanner`... n'existent pas sur ce système ; `users` n'est pas au catalogue.
        assert_eq!(ids, ["audio", "video", "docker"].map(String::from));
    }

    #[test]
    fn groups_outside_the_catalog_and_wheel_are_refused() {
        let mut m = model();
        assert_eq!(m.set("bob", "docker", true), Ok(()));
        assert_eq!(
            m.set("bob", "wheel", true),
            Err(Refusal::Group("wheel".into()))
        );
        assert_eq!(
            m.set("bob", "users", true),
            Err(Refusal::Group("users".into()))
        );
        assert_eq!(
            m.set("bob", "nope", true),
            Err(Refusal::Group("nope".into()))
        );
        assert_eq!(
            m.set_all("bob", ["video", "docker", "wheel"]),
            Err(Refusal::Group("wheel".into()))
        );
        assert_eq!(m.chosen("bob"), BTreeSet::from(["docker".to_owned()]));
        assert_eq!(
            m.set("alice", "video", true),
            Err(Refusal::Account("alice".into()))
        );
        assert_eq!(
            m.set("../x", "video", true),
            Err(Refusal::Account("../x".into()))
        );
    }

    #[test]
    fn groups_no_longer_offered_are_not_written() {
        let mut m = model();
        m.chosen.insert(
            "bob".into(),
            ["docker".to_owned(), "gone".to_owned()].into(),
        );
        assert_eq!(m.writable("bob"), BTreeSet::from(["docker".to_owned()]));
        assert!(m.changed());
        m.discard();
        assert!(!m.changed());
    }

    #[test]
    fn a_group_given_elsewhere_is_shown_and_locked() {
        let m = model();
        // glfuser est membre de wheel par le système, et a `audio` par nous.
        let wheel = m.state("glfuser", "wheel", false, false);
        assert!(wheel.active && wheel.locked);
        let audio = m.state("glfuser", "audio", false, false);
        assert!(audio.active && !audio.locked);
        let docker = m.state("glfuser", "docker", false, false);
        assert!(!docker.active && !docker.locked);
        // bob est un compte géré : seul son choix compte, verrouillé pendant la suppression.
        assert!(!m.state("bob", "video", false, false).active);
        assert!(!m.state("bob", "docker", false, false).locked);
        assert!(
            m.state("bob", "docker", false, true).locked,
            "locked while being deleted"
        );
    }

    #[test]
    fn created_accounts_are_tracked_then_forgotten() {
        let mut m = model();
        m.track("dave");
        assert_eq!(m.set("dave", "audio", true), Ok(()));
        assert!(m.changed());
        m.untrack("dave");
        assert!(!m.changed());
        assert_eq!(
            m.set("dave", "audio", true),
            Err(Refusal::Account("dave".into()))
        );
    }
}
