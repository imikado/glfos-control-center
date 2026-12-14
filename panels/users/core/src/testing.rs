//! Aides des tests internes : un système factice (noms inventés).

use std::path::PathBuf;

use glfos_core::contract::{UserAccount, UserGroup};

use crate::shared::SystemView;

pub(crate) fn user(name: &str, uid: u32, gid: u32) -> UserAccount {
    UserAccount {
        name: name.into(),
        uid,
        gid,
        gecos: String::new(),
        home: PathBuf::from(format!("/home/{name}")),
        shell: PathBuf::from("/run/current-system/sw/bin/bash"),
    }
}

/// `glfuser` (courant, administrateur), `alice` (administrateur), `bob`.
pub(crate) fn system() -> SystemView {
    SystemView {
        users: vec![
            user("root", 0, 0),
            user("glfuser", 1000, 100),
            user("alice", 1001, 100),
            user("bob", 1002, 100),
        ],
        groups: vec![
            UserGroup {
                name: "wheel".into(),
                gid: 1,
                members: vec!["glfuser".into(), "alice".into()],
            },
            UserGroup {
                name: "users".into(),
                gid: 100,
                members: vec![],
            },
            UserGroup {
                name: "video".into(),
                gid: 26,
                members: vec!["bob".into()],
            },
            UserGroup {
                name: "audio".into(),
                gid: 27,
                members: vec![],
            },
            UserGroup {
                name: "docker".into(),
                gid: 131,
                members: vec![],
            },
        ],
        declared: Some(
            ["glfuser", "alice", "bob"]
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        ),
        current_uid: 1000,
    }
}
