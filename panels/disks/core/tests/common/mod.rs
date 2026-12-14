//! Aides communes aux tests du panneau Disques.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glfos_panel_api::PanelBackend;
use glfos_panel_disks::format::infrastructure::DemoFormatter;
use glfos_panel_disks::inventory::infrastructure::StaticSource;
use glfos_panel_disks::nix::reader::{read_all, Reading};
use glfos_panel_disks::shared::MountEntry;
use glfos_panel_disks::{Backend, DisksBackend};
use glfos_panel_testkit::{NixosTree, TestPorts};

pub const LEGACY: &str = "hardware-configuration.nix";
pub const NIX: &str = "customConfig/GLF-Apps/disks/disks.nix";
pub const JSON: &str = "customConfig/GLF-Apps/disks/settings.json";

pub fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn fixture(name: &str) -> String {
    std::fs::read_to_string(manifest().join("tests/fixtures").join(name)).unwrap()
}

pub fn corpus_text(rel: &str) -> String {
    std::fs::read_to_string(manifest().join("../../../tests/corpus").join(rel)).unwrap()
}

pub fn corpus_hardware() -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(manifest().join("../../../tests/corpus/hardware-configuration"))
            .unwrap()
            .map(|e| {
                e.unwrap()
                    .path()
                    .file_stem()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
    names.sort();
    assert!(names.len() >= 7, "corpus absent");
    names
}

/// Backend chargé sur une arborescence simulée et un `lsblk` donné.
pub fn load(tree: &NixosTree, lsblk: &str) -> Backend {
    let t = TestPorts::with_tree(tree);
    let mut b = DisksBackend::with_parts(
        t.ports(),
        Arc::new(StaticSource(lsblk.to_owned())),
        Arc::new(DemoFormatter::default()),
    );
    let data = b.load_job()().expect("lecture");
    b.on_loaded(data).unwrap();
    b
}

pub fn tree_with_hardware(text: &str) -> NixosTree {
    NixosTree::fresh_install().with_file(LEGACY, text)
}

/// Montages (point -> entrée) lisibles d'un texte Nix ; les blocs non
/// reconnus sont comptés à part.
pub fn mounts_of(text: &str) -> (BTreeMap<String, MountEntry>, Vec<String>) {
    let mut ok = BTreeMap::new();
    let mut unsupported = vec![];
    for r in read_all(text).unwrap() {
        match r {
            Reading::Mount(m) => {
                ok.insert(m.mount_point.clone(), m);
            }
            Reading::Unsupported { mount_point, .. } => unsupported.push(mount_point),
        }
    }
    (ok, unsupported)
}

pub fn is_system(mp: &str) -> bool {
    glfos_panel_disks::shared::is_critical_mount(mp) || mp == "/"
}

pub fn exists(p: &Path) -> bool {
    p.exists()
}
