//! Comptes et groupes du système, tels que lus au chargement : sans E/S, pour
//! que le domaine puisse les interroger (§4.1).

use std::collections::BTreeSet;

use glfos_core::contract::{UserAccount, UserGroup};
use glfos_customized::accounts::ADMIN_GROUP;

/// UID du compte `nobody`.
const NOBODY_UID: u32 = 65534;

/// Comptes, groupes, comptes déclarés à NixOS et compte courant.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemView {
    /// `/etc/passwd`.
    pub users: Vec<UserAccount>,
    /// `/etc/group`.
    pub groups: Vec<UserGroup>,
    /// Comptes déclarés à NixOS (`/var/lib/nixos/declarative-users`) ; `None`
    /// si la liste est illisible.
    pub declared: Option<BTreeSet<String>>,
    /// UID du compte qui exécute l'interface.
    pub current_uid: u32,
}

/// Shell de connexion : ni vide, ni `nologin`, ni `false`.
fn valid_shell(shell: &std::path::Path) -> bool {
    let name = shell
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    !name.is_empty() && name != "nologin" && name != "false"
}

impl SystemView {
    /// Liste `declarative-users` (noms séparés par des blancs).
    pub fn parse_declared(list: &str) -> BTreeSet<String> {
        list.split_whitespace().map(str::to_owned).collect()
    }

    /// Compte par son nom.
    pub fn user(&self, name: &str) -> Option<&UserAccount> {
        self.users.iter().find(|u| u.name == name)
    }

    /// Compte courant.
    pub fn current_name(&self) -> Option<&str> {
        self.users
            .iter()
            .find(|u| u.uid == self.current_uid)
            .map(|u| u.name.as_str())
    }

    /// Comptes humains : UID d'au moins 1000 (hors `nobody`), shell valide.
    pub fn humans(&self) -> impl Iterator<Item = &UserAccount> {
        self.users
            .iter()
            .filter(|u| u.is_human() && u.uid != NOBODY_UID && valid_shell(&u.shell))
    }

    /// Le compte est humain.
    pub fn is_human(&self, name: &str) -> bool {
        self.humans().any(|u| u.name == name)
    }

    /// Le groupe existe sur ce système.
    pub fn group_exists(&self, name: &str) -> bool {
        self.groups.iter().any(|g| g.name == name)
    }

    /// Groupes d'un compte : principal et supplémentaires.
    pub fn groups_of(&self, name: &str) -> BTreeSet<String> {
        let primary = self.user(name).map(|u| u.gid);
        self.groups
            .iter()
            .filter(|g| Some(g.gid) == primary || g.members.iter().any(|m| m == name))
            .map(|g| g.name.clone())
            .collect()
    }

    /// Membres humains de `wheel` (supplémentaires ou de groupe principal).
    pub fn admins(&self) -> BTreeSet<String> {
        let Some(wheel) = self.groups.iter().find(|g| g.name == ADMIN_GROUP) else {
            return BTreeSet::new();
        };
        self.users
            .iter()
            .filter(|u| u.gid == wheel.gid)
            .map(|u| u.name.clone())
            .chain(wheel.members.iter().cloned())
            .filter(|name| self.is_human(name))
            .collect()
    }

    /// Compte déclaré à NixOS : lui ajouter des groupes ne fait pas échouer
    /// l'évaluation. Liste illisible : non.
    pub fn is_declared(&self, name: &str) -> bool {
        self.declared.as_ref().is_some_and(|d| d.contains(name))
    }
}
