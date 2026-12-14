//! Aides communes aux tests du panneau Partages réseau (TEST-12).
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use glfos_panel_api::{FileOp, PanelBackend};
use glfos_panel_network_shares::{backend, Backend};
use glfos_panel_testkit::{apply_ops, NixosTree, TestPorts};

pub const NIX: &str = "customConfig/GLF-Apps/network-shares/samba.nix";
pub const SERVER: &str = "customConfig/GLF-Apps/network-shares/samba-server.nix";
pub const JSON: &str = "customConfig/GLF-Apps/network-shares/settings.json";
pub const LEGACY_CLIENT: &str = "customConfig/samba.nix";
pub const LEGACY_SETUP: &str = "customConfig/samba_setup.nix";
pub const LEGACY_SERVER: &str = "customConfig/samba-server.nix";

/// Valeur témoin : ne doit apparaître dans aucune sortie du panneau.
pub const SENTINEL: &str = "T3m0in-S3cr3t-Zx9!";

/// Charge le panneau sur une arborescence simulée.
pub fn load_with(t: &TestPorts) -> Backend {
    let mut b = backend(&t.ports());
    let data = b.load_job()().expect("lecture");
    b.on_loaded(data).unwrap();
    b
}

pub fn load(tree: &NixosTree) -> Backend {
    load_with(&TestPorts::with_tree(tree))
}

/// Écrit la contribution du panneau dans l'arborescence.
pub fn apply(tree: &NixosTree, b: &Backend) -> NixosTree {
    let c = b.contribution().unwrap();
    let mut out = tree.clone();
    apply_ops(&mut out, &c.files).unwrap();
    out
}

/// Arborescence d'une installation avec une ancienne application.
pub fn legacy_tree(client: Option<&str>, setup: Option<&str>, server: Option<&str>) -> NixosTree {
    let mut t = NixosTree::fresh_install();
    for (rel, corpus) in [
        (LEGACY_CLIENT, client),
        (LEGACY_SETUP, setup),
        (LEGACY_SERVER, server),
    ] {
        if let Some(c) = corpus {
            t = t
                .with_corpus_file(rel, &format!("samba/{c}.nix"))
                .unwrap();
        }
    }
    t
}

/// Texte écrit par une contribution pour un fichier de nom donné.
pub fn written(files: &[FileOp], suffix: &str) -> Option<String> {
    files.iter().find_map(|op| match op {
        FileOp::Write { path, content, .. } if path.as_str().ends_with(suffix) => {
            Some(content.clone())
        }
        _ => None,
    })
}
