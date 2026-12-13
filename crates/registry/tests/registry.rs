//! Registre des panneaux compilés (spec §4.7) vu de l'extérieur : ce que le
//! helper et le pipeline en attendent. Tests boîte noire (TEST-02).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use glfos_core::contract::Ports;
use glfos_core::SystemPaths;
use glfos_panel_api::{is_valid_panel_id, NixosPath, GLF_APPS_DIR};

#[test]
fn registry_check_passes() {
    glfos_registry::check_registry().unwrap();
}

#[test]
fn descriptors_are_unique_and_well_formed() {
    let descriptors = glfos_registry::descriptors();
    let mut ids = BTreeSet::new();
    let mut managed = BTreeSet::new();
    for d in &descriptors {
        assert!(is_valid_panel_id(d.id), "{}", d.id);
        assert!(ids.insert(d.id), "duplicate panel {}", d.id);
        assert!(!d.title.is_empty() && !d.icon_name.is_empty(), "{}", d.id);
        assert!(d.data_version >= 1, "{}", d.id);
        // §4.6 : un panneau n'écrit que sous son dossier GLF-Apps.
        let paths = d.managed_paths().unwrap();
        assert_eq!(paths.len(), d.managed_files.len());
        for path in paths {
            assert!(
                path.is_under(&format!("{GLF_APPS_DIR}/{}", d.id)),
                "{}: {path}",
                d.id
            );
            assert!(managed.insert(path.clone()), "{path} managed twice");
        }
        for file in d.legacy_files {
            NixosPath::new(*file).unwrap();
        }
    }
}

#[test]
fn every_handler_belongs_to_a_registered_panel() {
    let ids: BTreeSet<&str> = glfos_registry::descriptors().iter().map(|d| d.id).collect();
    let mut seen = BTreeSet::new();
    for handler in glfos_registry::handlers() {
        assert!(ids.contains(handler.panel_id()), "{}", handler.panel_id());
        assert!(seen.insert(handler.panel_id().to_owned()));
    }
}

#[test]
fn backends_follow_the_descriptor_order() {
    let ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
    let descriptors = glfos_registry::descriptors();
    let backends = glfos_registry::backends(&ports);
    let a: Vec<&str> = descriptors.iter().map(|d| d.id).collect();
    let b: Vec<&str> = backends.iter().map(|b| b.descriptor().id).collect();
    assert_eq!(a, b);
}

/// Un handler refuse ce qu'il ne connaît pas, quel que soit le panneau
/// (§5.2 : seules les actions déclarées sont exécutées).
#[test]
fn handlers_refuse_unknown_or_malformed_actions() {
    let secrets = glfos_panel_api::SecretStore::new();
    for handler in glfos_registry::handlers() {
        for action in [
            serde_json::json!({"type": "rm_rf", "path": "/"}),
            serde_json::json!({}),
            serde_json::json!(null),
            serde_json::json!("write_marker"),
            serde_json::json!([{"type": "write_marker"}]),
        ] {
            assert!(
                handler.parse(&action, &secrets).is_err(),
                "{}: {action}",
                handler.panel_id()
            );
        }
    }
}
