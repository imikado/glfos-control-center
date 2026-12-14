//! Aides communes des tests boîte noire du panneau À propos (TEST-13).
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

use std::path::PathBuf;

use glfos_panel_about::{backend, Backend};
use glfos_panel_api::{Contribution, FileOp, PanelBackend};
use glfos_panel_testkit::{apply_ops, NixosTree, TestPorts};

pub const CUSTOMIZED: &str = "customized.nix";
pub const STATE: &str = "glf-customizer-state.nix";
pub const CONFIGURATION: &str = "{ ... }: {\n  networking.hostName = \"GLF-OS\";\n}\n";
pub const OS_RELEASE: &str =
    "NAME=GLF-OS\nPRETTY_NAME=\"GLF-OS (Rising) 26.11\"\nVERSION_ID=\"26.11\"\nBUILD_ID=\"26.11.20261202.ddb397f\"\n";

pub fn corpus_text(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/corpus")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn tree() -> NixosTree {
    tree_with(
        Some("customized/glf-customizer-0.3-persistent-hostname-accounts.nix"),
        Some("customizer-state/v1-advanced-accounts-hostname.nix"),
    )
}

pub fn tree_with(customized: Option<&str>, state: Option<&str>) -> NixosTree {
    let mut t = NixosTree::fresh_install()
        .with_file("flake.nix", corpus_text("flake/glfos-schema2-main.nix"))
        .with_file("configuration.nix", CONFIGURATION)
        .with_system_file(
            "/etc/glf/customizer/advanced.json",
            corpus_text("customizer-catalog/advanced.json"),
        )
        .with_system_file("/etc/os-release", OS_RELEASE)
        .with_system_file("/run/current-system/sw/bin/gnome-shell", "");
    t = match customized {
        Some(c) => t.with_file(CUSTOMIZED, corpus_text(c)),
        None => t.without(CUSTOMIZED),
    };
    match state {
        Some(s) => t.with_file(STATE, corpus_text(s)),
        None => t.without(STATE),
    }
}

pub fn load(t: &NixosTree) -> Backend {
    let ports = TestPorts::with_tree(t);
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
