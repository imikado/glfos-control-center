//! Aides communes des tests boîte noire du panneau Utilisateurs (TEST-13).
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

use std::path::PathBuf;
use std::sync::Arc;

use glfos_panel_api::{Contribution, FileOp, PanelBackend};
use glfos_panel_testkit::doubles::{account, group, FakeUsers};
use glfos_panel_testkit::{apply_ops, NixosTree, TestPorts};
use glfos_panel_users::{backend, Backend};
use secrecy::SecretString;

/// Mot de passe témoin : ne doit apparaître nulle part hors de l'entrée standard.
pub const PASSWORD: &str = "SENTINEL-DO-NOT-LEAK-7f3a";

pub fn corpus_text(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/corpus")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn secret(text: &str) -> SecretString {
    SecretString::from(text.to_owned())
}

pub const CUSTOMIZED: &str = "customized.nix";
pub const STATE: &str = "glf-customizer-state.nix";

/// Système de référence : catalogue avec l'entrée `accounts`, région persistante
/// (nom de machine, alice administrateur, bob, groupe de glfuser), état durable.
pub fn tree() -> NixosTree {
    tree_with(
        Some("customized/glf-customizer-0.3-persistent-hostname-accounts.nix"),
        Some("customizer-state/v1-advanced-accounts-hostname.nix"),
        Some("customizer-catalog/advanced.json"),
    )
}

pub fn tree_with(
    customized: Option<&str>,
    state: Option<&str>,
    advanced: Option<&str>,
) -> NixosTree {
    let mut t = NixosTree::fresh_install()
        .with_file("configuration.nix", "{ ... }: { }\n")
        .with_system_file("/var/lib/nixos/declarative-users", "glfuser alice bob");
    if let Some(a) = advanced {
        t = t.with_system_file("/etc/glf/customizer/advanced.json", corpus_text(a));
    }
    t = match customized {
        Some(c) => t.with_file(CUSTOMIZED, corpus_text(c)),
        None => t.without(CUSTOMIZED),
    };
    match state {
        Some(s) => t.with_file(STATE, corpus_text(s)),
        None => t.without(STATE),
    }
}

pub fn fake_users() -> FakeUsers {
    FakeUsers::new(
        vec![
            account("root", 0),
            account("glfuser", 1000),
            account("alice", 1001),
            account("bob", 1002),
        ],
        vec![
            group("wheel", 1, &["glfuser", "alice"]),
            group("users", 100, &[]),
            group("video", 26, &["bob"]),
            group("audio", 27, &[]),
            group("lp", 28, &[]),
            group("docker", 131, &[]),
        ],
        "glfuser",
    )
}

pub fn load(t: &NixosTree) -> Backend {
    let mut ports = TestPorts::with_tree(t);
    ports.users = Arc::new(fake_users());
    let mut b = backend(&ports.ports());
    let data = b.load_job()().expect("lecture");
    b.on_loaded(data).unwrap();
    b
}

pub fn applied(t: &NixosTree, c: &Contribution) -> NixosTree {
    let mut out = t.clone();
    apply_ops(&mut out, &c.files).unwrap();
    out
}

pub fn region(c: &Contribution) -> String {
    c.files
        .iter()
        .find_map(|o| match o {
            FileOp::EditRegion { content, .. } => Some(content.clone()),
            _ => None,
        })
        .expect("région persistante")
}

pub fn state_text(c: &Contribution) -> String {
    c.files
        .iter()
        .find_map(|o| match o {
            FileOp::Write { path, content, .. } if path.as_str() == STATE => Some(content.clone()),
            _ => None,
        })
        .expect("état durable")
}
