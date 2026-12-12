//! Tests de fumée du panneau, générés par `cargo xtask new-panel` : contrat
//! de base de `PanelBackend` (§4.3), sans E/S. Les tests boîte noire du
//! panneau vont dans `core/tests/<fonctionnalité>/` (équipe Tests).

use super::*;
use glfos_core::SystemPaths;
use glfos_panel_api::ExpectedFile;

fn ports(mode: RunMode) -> Ports {
    let mut ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
    ports.mode = mode;
    ports
}

/// Backend chargé avec les données factices du mode `--demo`.
fn loaded() -> Backend {
    let mut backend = backend(&ports(RunMode::Demo));
    let data = backend.load_job()().unwrap();
    backend.on_loaded(data).unwrap();
    backend
}

/// Backend chargé à partir de contenus de fichiers donnés.
fn loaded_from(settings: Option<&str>, nix: Option<&str>) -> Backend {
    let mut snapshot = files::demo_snapshot(&SystemPaths::under_root("/nonexistent")).unwrap();
    for (file, content) in [(&mut snapshot.settings, settings), (&mut snapshot.nix, nix)] {
        file.content = content.map(|c| c.as_bytes().to_vec());
        file.expected = ExpectedFile::from_content(file.content.as_deref());
    }
    let mut backend = backend(&ports(RunMode::System));
    backend.on_loaded(Loaded::new(snapshot)).unwrap();
    backend
}

fn written(contribution: &Contribution, name: &str) -> String {
    contribution
        .files
        .iter()
        .find_map(|op| match op {
            FileOp::Write { path, content, .. } if path.as_str().ends_with(name) => {
                Some(content.clone())
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn descriptor_is_valid() {
    DESCRIPTOR.check().unwrap();
    assert_eq!(descriptor().id, "{{id}}");
    assert!(privileged_handler().is_none());
}

#[test]
fn not_loaded_refuses_to_contribute() {
    let backend = backend(&ports(RunMode::System));
    assert!(!backend.has_pending_changes());
    assert_eq!(backend.contribution().unwrap_err(), PanelError::NotLoaded);
}

#[test]
fn fresh_system_has_nothing_to_apply() {
    let backend = loaded();
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    assert!(backend.pending_summary().is_empty());
    assert!(backend.contribution().unwrap().is_empty());
}

#[test]
fn every_feature_starts_unchanged() {
    let backend = loaded();
    for feature in backend.features().all() {
        assert!(!feature.has_pending_changes(), "{}", feature.name());
        assert!(feature.validate().is_empty(), "{}", feature.name());
    }
}

#[test]
fn written_files_are_read_back_unchanged() {
    // `.nix` absent : les deux fichiers sont régénérés.
    let backend = loaded_from(Some(&nix::encode_settings(&Features::default(), "").unwrap()), None);
    assert!(backend.has_pending_changes());
    let contribution = backend.contribution().unwrap();
    assert_eq!(contribution.files.len(), 2);
    assert_eq!(contribution.rebuild, RebuildMode::Switch);
    let nix_text = written(&contribution, nix::NIX_FILE);
    assert!(nix_text.starts_with("# glfos-control-center: panel={{id}} version=1\n"));

    // Relus tels qu'écrits : rien à appliquer.
    let json = written(&contribution, nix::SETTINGS_FILE);
    let backend = loaded_from(Some(&json), Some(&nix_text));
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
}

#[test]
fn unreadable_files_degrade_the_panel() {
    let future = r#"{"panel": "{{id}}", "data_version": 99, "generated": {}, "settings": {}}"#;
    let cases = [
        (Some("{"), None),
        (Some(future), None),
        (None, Some("{ ... }: { }\n")),
    ];
    for (settings, nix) in cases {
        let backend = loaded_from(settings, nix);
        assert!(
            matches!(backend.availability(), Availability::Degraded(_)),
            "{settings:?} {nix:?}"
        );
        assert!(matches!(backend.contribution(), Err(PanelError::Degraded(_))));
    }

    // `.nix` modifié à la main : jamais écrasé.
    let json = nix::encode_settings(&Features::default(), "generated").unwrap();
    let backend = loaded_from(Some(&json), Some("edited"));
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
}

#[test]
fn load_failure_degrades_and_never_empties() {
    let mut backend = loaded();
    backend.on_load_failed(PanelError::Read {
        path: "/etc/nixos/x".into(),
        message: "permission denied".into(),
    });
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(!backend.health().is_empty());
    assert!(matches!(backend.contribution(), Err(PanelError::Degraded(_))));
}
