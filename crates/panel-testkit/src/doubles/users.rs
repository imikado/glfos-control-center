//! Utilisateurs et groupes factices ([`FakeUsers`]).

use std::path::PathBuf;
use std::sync::Mutex;

use glfos_core::contract::{PortError, SystemUsers, UserAccount, UserGroup};

use crate::calls::{lock, CallLog};

/// Un appel reçu par [`FakeUsers`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsersCall {
    /// `users()`.
    Users,
    /// `groups()`.
    Groups,
    /// `current_user()`.
    CurrentUser,
}

#[derive(Debug)]
struct State {
    users: Vec<UserAccount>,
    groups: Vec<UserGroup>,
    current: String,
    failure: Option<PortError>,
}

/// [`SystemUsers`] en mémoire. Par défaut : `root`, `nobody`, l'utilisateur
/// courant `glfuser` (UID 1000) et `alice` (UID 1001), avec les groupes
/// `wheel`, `users` et `networkmanager`. Noms factices du corpus (TEST-00).
#[derive(Debug)]
pub struct FakeUsers {
    state: Mutex<State>,
    calls: CallLog<UsersCall>,
}

/// Construit un compte factice (`/home/<nom>`, bash).
pub fn account(name: &str, uid: u32) -> UserAccount {
    UserAccount {
        name: name.to_owned(),
        uid,
        gid: if uid == 0 { 0 } else { 100 },
        gecos: String::new(),
        home: if uid == 0 {
            PathBuf::from("/root")
        } else {
            PathBuf::from(format!("/home/{name}"))
        },
        shell: PathBuf::from("/run/current-system/sw/bin/bash"),
    }
}

/// Construit un groupe factice.
pub fn group(name: &str, gid: u32, members: &[&str]) -> UserGroup {
    UserGroup {
        name: name.to_owned(),
        gid,
        members: members.iter().map(|m| (*m).to_owned()).collect(),
    }
}

impl Default for FakeUsers {
    fn default() -> Self {
        let mut nobody = account("nobody", 65534);
        nobody.home = PathBuf::from("/var/empty");
        FakeUsers::new(
            vec![
                account("root", 0),
                account("glfuser", 1000),
                account("alice", 1001),
                nobody,
            ],
            vec![
                group("root", 0, &[]),
                group("wheel", 1, &["glfuser"]),
                group("users", 100, &["glfuser", "alice"]),
                group("networkmanager", 57, &["glfuser"]),
            ],
            "glfuser",
        )
    }
}

impl FakeUsers {
    /// Comptes et groupes donnés ; `current` doit être l'un des comptes.
    pub fn new(users: Vec<UserAccount>, groups: Vec<UserGroup>, current: &str) -> Self {
        FakeUsers {
            state: Mutex::new(State {
                users,
                groups,
                current: current.to_owned(),
                failure: None,
            }),
            calls: CallLog::new(),
        }
    }

    /// Journal des appels.
    pub fn calls(&self) -> &CallLog<UsersCall> {
        &self.calls
    }

    /// Ajoute un compte.
    pub fn add_user(&self, user: UserAccount) -> &Self {
        lock(&self.state).users.push(user);
        self
    }

    /// Ajoute un groupe.
    pub fn add_group(&self, group: UserGroup) -> &Self {
        lock(&self.state).groups.push(group);
        self
    }

    /// Toute lecture échoue (`/etc/passwd` illisible) : le panneau doit
    /// passer en `Degraded`, jamais afficher une liste vide.
    pub fn fail(&self, error: PortError) -> &Self {
        lock(&self.state).failure = Some(error);
        self
    }

    fn check(&self) -> Result<(), PortError> {
        match &lock(&self.state).failure {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
}

impl SystemUsers for FakeUsers {
    fn users(&self) -> Result<Vec<UserAccount>, PortError> {
        self.calls.record(UsersCall::Users);
        self.check()?;
        Ok(lock(&self.state).users.clone())
    }

    fn groups(&self) -> Result<Vec<UserGroup>, PortError> {
        self.calls.record(UsersCall::Groups);
        self.check()?;
        Ok(lock(&self.state).groups.clone())
    }

    fn current_user(&self) -> Result<UserAccount, PortError> {
        self.calls.record(UsersCall::CurrentUser);
        self.check()?;
        let state = lock(&self.state);
        state
            .users
            .iter()
            .find(|u| u.name == state.current)
            .cloned()
            .ok_or_else(|| PortError::Other(format!("unknown current user {}", state.current)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_failure() {
        let users = FakeUsers::default();
        assert_eq!(users.current_user().unwrap().uid, 1000);
        let humans: Vec<_> = users
            .users()
            .unwrap()
            .into_iter()
            .filter(UserAccount::is_human)
            .map(|u| u.name)
            .collect();
        assert_eq!(humans, ["glfuser", "alice"]);
        users
            .add_user(account("bob", 1002))
            .add_group(group("docker", 131, &["bob"]));
        assert_eq!(users.groups().unwrap().len(), 5);
        users.fail(PortError::Io {
            path: "/etc/passwd".into(),
            message: "permission denied".into(),
        });
        assert!(users.users().is_err());
        assert_eq!(users.calls().len(), 4);
    }
}
