//! Aides communes des tests boîte noire du panneau Personnalisation (TEST-13).
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

use std::path::PathBuf;

use glfos_panel_api::{Contribution, FileOp, PanelBackend};
use glfos_panel_customization::{backend, Backend};
use glfos_panel_testkit::{apply_ops, NixosTree, TestPorts};

pub fn corpus_text(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/corpus")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub const CUSTOMIZED: &str = "customized.nix";
pub const STATE: &str = "glf-customizer-state.nix";
pub const FLAKE: &str = "flake.nix";

/// Système de référence : catalogues du corpus, `customized.nix` 0.3 avec mode
/// avancé, état durable v1, flake de schéma 2 sur `main`, GNOME installé.
pub fn tree() -> NixosTree {
    tree_with(
        Some("customized/glf-customizer-0.3-real-advanced.nix"),
        Some("customizer-state/v1-real-advanced.nix"),
    )
}

pub fn tree_with(customized: Option<&str>, state: Option<&str>) -> NixosTree {
    tree_full(
        customized,
        state,
        Some("customizer-catalog/advanced-without-accounts.json"),
    )
}

/// Comme `tree_with`, avec le catalogue avancé au choix (`None` : absent).
pub fn tree_full(
    customized: Option<&str>,
    state: Option<&str>,
    advanced: Option<&str>,
) -> NixosTree {
    let mut t = NixosTree::fresh_install()
        .with_file(FLAKE, corpus_text("flake/glfos-schema2-main.nix"))
        .with_file("configuration.nix", "{ ... }: { }\n")
        .with_system_file(
            "/etc/glf/customizer/catalog.json",
            corpus_text("customizer-catalog/catalog.json"),
        )
        .with_system_file("/run/current-system/sw/bin/gnome-shell", "");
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

/// Backend chargé sur l'arborescence `t`.
pub fn load(t: &NixosTree) -> Backend {
    let ports = TestPorts::with_tree(t);
    let mut b = backend(&ports.ports());
    let data = b.load_job()().expect("lecture");
    b.on_loaded(data).unwrap();
    b
}

/// Applique la contribution à l'arborescence, comme le ferait le pipeline.
pub fn applied(t: &NixosTree, c: &Contribution) -> NixosTree {
    let mut out = t.clone();
    apply_ops(&mut out, &c.files).unwrap();
    out
}

pub fn region_ops(c: &Contribution) -> Vec<&FileOp> {
    c.files
        .iter()
        .filter(|o| matches!(o, FileOp::EditRegion { .. }))
        .collect()
}

/// État durable après application de la contribution sur `t` (les `EditKeys`
/// y sont exécutés comme le fait le helper).
pub fn state_after(t: &NixosTree, c: &Contribution) -> Option<String> {
    let mut next = t.clone();
    apply_ops(&mut next, &c.files).expect("apply");
    next.get_str(STATE)
}
