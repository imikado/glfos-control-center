//! Tests internes du panneau : contrat de `PanelBackend` (§4.3), sans E/S,
//! sur le corpus de `tests/corpus/` (fichiers réels anonymisés).

use super::*;
use glfos_core::SystemPaths;
use glfos_customized::writer::PERSISTENT_REGION;
use glfos_panel_api::{ExpectedFile, FileOp, KeyValue, RebuildMode};
use shared::Reading;

macro_rules! corpus {
    ($path:literal) => {
        include_str!(concat!("../../../../tests/corpus/", $path))
    };
}

const ADVANCED: &str = corpus!("customizer-catalog/advanced.json");
const FLAKE: &str = corpus!("flake/glfos-schema2-main.nix");
const CUSTOMIZED: &str = corpus!("customized/glf-customizer-0.3-persistent-hostname-accounts.nix");
const STATE: &str = corpus!("customizer-state/v1-advanced-accounts-hostname.nix");
const FOREIGN: &str = corpus!("customized/hand-edited-outside-region-foreign-imports.nix");
const CONFIGURATION: &str = "{ ... }: {\n  networking.hostName = \"GLF-OS\";\n}\n";

fn ports(mode: RunMode) -> Ports {
    let mut ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
    ports.mode = mode;
    ports
}

fn file(snapshot: &mut files::ReadFile, content: Option<&str>) {
    snapshot.content = content.map(|c| c.as_bytes().to_vec());
    snapshot.expected = ExpectedFile::from_content(snapshot.content.as_deref());
}

/// Backend chargé à partir de contenus de fichiers donnés.
fn loaded_from(customized: Option<&str>, state: Option<&str>) -> Backend {
    let paths = SystemPaths::under_root("/nonexistent");
    let mut snapshot = files::demo_snapshot(&paths).unwrap();
    snapshot.advanced.content = Some(ADVANCED.as_bytes().to_vec());
    file(&mut snapshot.customized, customized);
    file(&mut snapshot.state, state);
    file(&mut snapshot.flake, Some(FLAKE));
    file(&mut snapshot.configuration, Some(CONFIGURATION));
    let mut backend = backend(&ports(RunMode::System));
    backend.on_loaded(Loaded::new(snapshot)).unwrap();
    backend
}

fn loaded() -> Backend {
    loaded_from(Some(CUSTOMIZED), Some(STATE))
}

#[test]
fn an_untouched_panel_asks_for_nothing() {
    let backend = loaded();
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    assert!(backend.contribution().unwrap().is_empty());
    assert_eq!(
        backend.features().hostname.choice().stored(),
        Some("glf-laptop")
    );
}

#[test]
fn a_new_name_goes_to_the_persistent_region_and_the_state() {
    let mut backend = loaded();
    assert_eq!(backend.features_mut().hostname.set("salon"), None);
    assert!(backend.has_pending_changes());
    let contribution = backend.contribution().unwrap();
    assert_eq!(contribution.rebuild, RebuildMode::Switch);
    let [FileOp::EditRegion {
        region,
        content,
        path,
        ..
    }, FileOp::EditKeys {
        set,
        remove,
        path: state_path,
        ..
    }] = contribution.files.as_slice()
    else {
        panic!("unexpected plan: {:?}", contribution.files);
    };
    assert_eq!(region, PERSISTENT_REGION);
    assert_eq!(path.as_str(), "customized.nix");
    assert_eq!(state_path.as_str(), "glf-customizer-state.nix");
    assert!(content.contains("networking.hostName = lib.mkForce \"salon\";"));
    // Les comptes de la région sont recopiés, pas perdus.
    assert!(content.contains("users.users.\"alice\""));
    assert!(content.contains("users.users.\"glfuser\".extraGroups"));
    assert_eq!(set.get("hostname"), Some(&KeyValue::Text("salon".into())));
    assert_eq!(remove, &["hostname".to_owned()]);
    assert!(contribution
        .files
        .iter()
        .all(|op| !op.path().as_str().contains("configuration")));
}

#[test]
fn the_installed_name_is_not_written_as_a_choice() {
    let mut backend = loaded_from(
        Some(corpus!("customized/no-markers.nix")),
        Some(corpus!("customizer-state/v1-without-advanced.nix")),
    );
    assert_eq!(backend.features_mut().hostname.set("GLF-OS"), None);
    assert!(!backend.has_pending_changes());
    assert!(backend.contribution().unwrap().is_empty());
    backend.features_mut().hostname.set("salon");
    let contribution = backend.contribution().unwrap();
    assert_eq!(contribution.files.len(), 2);
    assert!(matches!(contribution.files[0], FileOp::Write { .. }));
}

#[test]
fn an_invalid_name_blocks_the_application_with_a_message() {
    let mut backend = loaded();
    assert!(backend.features_mut().hostname.set("Bad Name").is_some());
    let errors = backend.validate().unwrap_err();
    assert!(errors.iter().any(|e| e.message.contains("lowercase")));
    assert!(backend.contribution().is_err());
    backend.features_mut().hostname.forget_invalid();
    assert!(backend.validate().is_ok());
}

#[test]
fn foreign_imports_block_the_name_with_a_message_and_write_nothing() {
    let mut backend = loaded_from(Some(FOREIGN), Some(STATE));
    backend.features_mut().hostname.set("salon");
    let errors = backend.validate().unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains("imports")),
        "{errors:?}"
    );
    assert!(backend.contribution().is_err());
}

#[test]
fn an_unreadable_state_locks_the_name_but_not_the_information() {
    let backend = loaded_from(Some(CUSTOMIZED), Some("not a state"));
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.features().hostname.choice().is_editable());
    assert!(backend.features().system_info.info().is_some());
    assert!(backend.health().iter().any(|i| i.message.contains("state")));
}

#[test]
fn unreadable_information_is_unknown_not_empty() {
    let mut backend = loaded();
    let paths = SystemPaths::under_root("/nonexistent");
    let mut snapshot = files::demo_snapshot(&paths).unwrap();
    snapshot.facts.os_version = Reading::Unavailable("gone".into());
    snapshot.facts.generation = Reading::from_text(Some("   ".into()), "empty");
    backend.on_loaded(Loaded::new(snapshot)).unwrap();
    let info = backend.features().system_info.info().unwrap();
    assert_eq!(info.version, Reading::Unavailable("gone".into()));
    assert!(!info.generation.is_known());
    assert!(backend.health().len() >= 2);
}

#[test]
fn a_degraded_read_keeps_the_panel_read_only() {
    let mut backend = loaded();
    backend.on_load_failed(PanelError::Read {
        path: "/etc/nixos/customized.nix".into(),
        message: "denied".into(),
    });
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(backend.contribution().is_err());
    assert!(backend.features().system_info.info().is_none());
}

#[test]
fn demo_data_loads_and_discard_restores() {
    let mut backend = backend(&ports(RunMode::Demo));
    let data = backend.load_job()().unwrap();
    backend.on_loaded(data).unwrap();
    assert!(backend.is_ready());
    assert_eq!(
        backend.features().hostname.choice().shown(),
        Some("glf-salon")
    );
    backend.features_mut().hostname.set("autre");
    assert!(backend.has_pending_changes());
    backend.discard();
    assert!(!backend.has_pending_changes());
    assert!(backend
        .features()
        .system_info
        .info()
        .is_some_and(|i| i.system.is_known()));
}
