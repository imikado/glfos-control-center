//! Comptes et groupes du système (port [`SystemUsers`]) : `/etc/passwd` et
//! `/etc/group`, lisibles par tous. Repris de glf-customizer
//! (`infrastructure/users.rs`).
//!
//! Un fichier absent ou illisible est une **erreur** (le panneau passe en
//! `Degraded`), jamais une liste vide (§4.3). Une ligne mal formée est
//! ignorée, comme dans glf-customizer.
//!
//! **Bloquant** : à appeler hors du thread GTK (§7).

use std::path::{Path, PathBuf};

use glfos_core::contract::{FileSystem, PortError, SystemUsers, UserAccount, UserGroup};
use glfos_core::SystemPaths;

use crate::fs::{io_error, LocalFileSystem};

/// Lit `/etc/passwd` et `/etc/group` (chemins de [`SystemPaths`]).
#[derive(Debug, Clone)]
pub struct EtcUsers {
    passwd: PathBuf,
    group: PathBuf,
    fs: LocalFileSystem,
}

impl EtcUsers {
    /// Adaptateur sur les fichiers de `paths` (bac à sable compris).
    pub fn new(paths: &SystemPaths) -> Self {
        EtcUsers {
            passwd: paths.passwd.clone(),
            group: paths.group.clone(),
            fs: LocalFileSystem::for_user(),
        }
    }

    fn read_text(&self, path: &Path) -> Result<String, PortError> {
        let bytes = self
            .fs
            .read(path)?
            .ok_or_else(|| io_error(path, "file does not exist"))?;
        String::from_utf8(bytes).map_err(|_| io_error(path, "not valid UTF-8"))
    }
}

/// Analyse une ligne de `/etc/passwd` (`nom:x:uid:gid:gecos:home:shell`).
/// Le champ GECOS est réduit au nom complet (avant la première virgule).
pub fn parse_passwd_line(line: &str) -> Option<UserAccount> {
    let fields: Vec<&str> = line.split(':').collect();
    let [name, _, uid, gid, gecos, home, shell] = fields.as_slice() else {
        return None;
    };
    if name.is_empty() {
        return None;
    }
    Some(UserAccount {
        name: (*name).to_owned(),
        uid: uid.parse().ok()?,
        gid: gid.parse().ok()?,
        gecos: gecos.split(',').next().unwrap_or_default().to_owned(),
        home: PathBuf::from(home),
        shell: PathBuf::from(shell),
    })
}

/// Analyse une ligne de `/etc/group` (`nom:x:gid:membre1,membre2`).
pub fn parse_group_line(line: &str) -> Option<UserGroup> {
    let fields: Vec<&str> = line.split(':').collect();
    let [name, _, gid, members] = fields.as_slice() else {
        return None;
    };
    if name.is_empty() {
        return None;
    }
    Some(UserGroup {
        name: (*name).to_owned(),
        gid: gid.parse().ok()?,
        members: members
            .split(',')
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_owned)
            .collect(),
    })
}

/// Comptes d'un contenu de `/etc/passwd` (lignes mal formées ignorées).
pub fn parse_passwd(content: &str) -> Vec<UserAccount> {
    content.lines().filter_map(parse_passwd_line).collect()
}

/// Groupes d'un contenu de `/etc/group` (lignes mal formées ignorées).
pub fn parse_group(content: &str) -> Vec<UserGroup> {
    content.lines().filter_map(parse_group_line).collect()
}

impl SystemUsers for EtcUsers {
    fn users(&self) -> Result<Vec<UserAccount>, PortError> {
        Ok(parse_passwd(&self.read_text(&self.passwd)?))
    }

    fn groups(&self) -> Result<Vec<UserGroup>, PortError> {
        Ok(parse_group(&self.read_text(&self.group)?))
    }

    /// Compte de l'UID réel du processus dans `/etc/passwd`. S'il n'y figure
    /// pas (bac à sable, annuaire réseau), compte reconstitué à partir de
    /// `USER`, `HOME` et `SHELL`.
    fn current_user(&self) -> Result<UserAccount, PortError> {
        let uid = rustix::process::getuid().as_raw();
        if let Some(account) = self.users()?.into_iter().find(|u| u.uid == uid) {
            return Ok(account);
        }
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        match (var("USER"), var("HOME")) {
            (Some(name), Some(home)) => Ok(UserAccount {
                name: name.to_string_lossy().into_owned(),
                uid,
                gid: rustix::process::getgid().as_raw(),
                gecos: String::new(),
                home: PathBuf::from(home),
                shell: var("SHELL").map(PathBuf::from).unwrap_or_default(),
            }),
            _ => Err(io_error(&self.passwd, format!("no account with uid {uid}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWD: &str = "root:x:0:0:System administrator:/root:/run/current-system/sw/bin/bash
nobody:x:65534:65534:Unprivileged account:/var/empty:/run/current-system/sw/bin/nologin
alice:x:1000:100:Alice Martin,,,:/home/alice:/run/current-system/sw/bin/bash
bob:x:1001:100:Bob:/home/bob:/run/current-system/sw/bin/zsh
broken line
:x:1:1::/:/bin/sh
bad:x:notanumber:1::/:/bin/sh
";

    const GROUP: &str = "root:x:0:
wheel:x:1:alice
users:x:100:
audio:x:17:alice,bob
broken
";

    fn sandbox(passwd: Option<&str>, group: Option<&str>) -> (tempfile::TempDir, EtcUsers) {
        let tmp = tempfile::tempdir().unwrap();
        let paths = SystemPaths::under_root(tmp.path());
        std::fs::create_dir_all(paths.passwd.parent().unwrap()).unwrap();
        if let Some(p) = passwd {
            std::fs::write(&paths.passwd, p).unwrap();
        }
        if let Some(g) = group {
            std::fs::write(&paths.group, g).unwrap();
        }
        (tmp, EtcUsers::new(&paths))
    }

    #[test]
    fn accounts_and_groups_are_read() {
        let (_tmp, users) = sandbox(Some(PASSWD), Some(GROUP));
        let accounts = users.users().unwrap();
        let names: Vec<_> = accounts.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["root", "nobody", "alice", "bob"]);
        let alice = &accounts[2];
        assert_eq!(alice.gecos, "Alice Martin");
        assert_eq!(alice.home, Path::new("/home/alice"));
        assert!(alice.is_human());
        assert!(!accounts[1].is_human());

        let groups = users.groups().unwrap();
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[3].members, ["alice", "bob"]);
        assert!(groups[0].members.is_empty());
    }

    #[test]
    fn missing_file_is_an_error_not_an_empty_list() {
        let (_tmp, users) = sandbox(None, None);
        assert!(users.users().is_err());
        assert!(users.groups().is_err());
        assert!(users.current_user().is_err() || std::env::var_os("USER").is_some());
    }

    #[test]
    fn current_user_is_found_by_uid() {
        let uid = rustix::process::getuid().as_raw();
        let passwd = format!("me:x:{uid}:{uid}:Me,office:/home/me:/bin/sh\n");
        let (_tmp, users) = sandbox(Some(&passwd), Some(""));
        let me = users.current_user().unwrap();
        assert_eq!(me.name, "me");
        assert_eq!(me.gecos, "Me");
    }
}
