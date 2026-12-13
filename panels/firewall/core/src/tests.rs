//! Tests internes de l'assemblage du panneau : contrat de base de
//! `PanelBackend` (§4.3), chargement, reprise des modifications à la main,
//! migration. Les tests boîte noire (corpus, parité, contrat) vont dans
//! `core/tests/` (équipe Tests).

use super::*;
use glfos_core::SystemPaths;
use glfos_panel_api::ExpectedFile;

use crate::shared::{PortSpec, Protocol, Rule};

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
fn loaded_from3(settings: Option<&str>, nix: Option<&str>, legacy: Option<&str>) -> Backend {
    let mut snapshot = files::demo_snapshot(&SystemPaths::under_root("/nonexistent")).unwrap();
    snapshot.default_nix = Some(snapshot.legacy.clone());
    snapshot.default_nix.as_mut().unwrap().content =
        Some(b"{ imports = [ ./firewall.nix ]; }".to_vec());
    for (file, content) in [
        (&mut snapshot.settings, settings),
        (&mut snapshot.nix, nix),
        (&mut snapshot.legacy, legacy),
    ] {
        file.content = content.map(|c| c.as_bytes().to_vec());
        file.expected = ExpectedFile::from_content(file.content.as_deref());
    }
    let mut backend = backend(&ports(RunMode::System));
    backend.on_loaded(Loaded::new(snapshot)).unwrap();
    backend
}

fn loaded_from(settings: Option<&str>, nix: Option<&str>) -> Backend {
    loaded_from3(settings, nix, None)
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

const LEGACY: &str = "# nfm:rule:SSH:tcp:22\n# nfm:rule:Valheim:both:2456-2458\n{ lib, config, pkgs, ... }:\n{\n  networking.firewall = {\n    enable = true;\n    allowedTCPPorts = [ 22 ];\n    allowedUDPPorts = [  ];\n    allowedTCPPortRanges = [\n      { from = 2456; to = 2458; }\n    ];\n    allowedUDPPortRanges = [\n      { from = 2456; to = 2458; }\n    ];\n    trustedInterfaces = [ \"docker0\" ];\n  };\n}\n";

#[test]
fn descriptor_is_valid() {
    DESCRIPTOR.check().unwrap();
    assert_eq!(descriptor().id, "firewall");
    assert!(privileged_handler().is_none());
}

#[test]
fn not_loaded_refuses_to_contribute() {
    let backend = backend(&ports(RunMode::System));
    assert!(!backend.has_pending_changes());
    assert_eq!(backend.contribution().unwrap_err(), PanelError::NotLoaded);
}

#[test]
fn demo_data_is_loaded_and_unchanged() {
    let backend = loaded();
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    assert!(backend.contribution().unwrap().is_empty());
    assert_eq!(backend.features().rules.items().len(), 6);
    assert_eq!(
        backend.features().interfaces.trusted(),
        ["docker0", "virbr0"]
    );
}

#[test]
fn fresh_system_starts_enabled_and_empty() {
    let backend = loaded_from(None, None);
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    assert!(backend.features().rules.settings().unwrap().enable);
    assert!(backend.migrations().is_empty());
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
fn edit_then_contribute_then_read_back_unchanged() {
    let mut backend = loaded_from(None, None);
    backend
        .features_mut()
        .rules
        .add(Rule::new("SSH", Protocol::Tcp, PortSpec::Single(22)))
        .unwrap();
    backend.features_mut().interfaces.add("br0").unwrap();
    assert!(backend.has_pending_changes());
    assert_eq!(backend.pending_summary().len(), 2);
    let contribution = backend.contribution().unwrap();
    assert_eq!(contribution.files.len(), 2);
    assert_eq!(contribution.rebuild, RebuildMode::Switch);
    let nix_text = written(&contribution, nix::NIX_FILE);
    assert!(nix_text.contains("allowedTCPPorts = [ 22 ];"), "{nix_text}");

    let json = written(&contribution, nix::SETTINGS_FILE);
    let backend = loaded_from(Some(&json), Some(&nix_text));
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    assert_eq!(backend.features().rules.items().len(), 1);
}

#[test]
fn invalid_changes_block_the_contribution() {
    let mut backend = loaded_from(None, None);
    assert!(backend.features_mut().interfaces.add("bad name").is_err());
    backend
        .features_mut()
        .rules
        .add(Rule::new("A", Protocol::Tcp, PortSpec::Single(1)))
        .unwrap();
    backend.discard();
    assert!(!backend.has_pending_changes());
    assert!(backend.validate().is_ok());
}

#[test]
fn legacy_file_is_migrated_with_names() {
    let backend = loaded_from3(None, None, Some(LEGACY));
    assert_eq!(backend.availability(), Availability::Available);
    let names: Vec<_> = backend
        .features()
        .rules
        .items()
        .iter()
        .map(|r| (r.name.as_str(), r.protocol))
        .collect();
    assert_eq!(names, [("SSH", Protocol::Tcp), ("Valheim", Protocol::Both)]);
    assert_eq!(backend.features().interfaces.trusted(), ["docker0"]);
    assert!(backend.has_pending_changes());
    assert_eq!(backend.pending_summary()[0].kind, ChangeKind::Migration);

    let migrations = backend.migrations();
    assert_eq!(migrations.len(), 1);
    let ops = migrations[0].operations(&[]).unwrap();
    assert!(matches!(ops[0], FileOp::RemoveImport { .. }));
    assert!(matches!(ops[1], FileOp::Delete { .. }));
    assert!(migrations[0]
        .operations(&["customConfig/firewall.nix".into()])
        .is_err());

    let contribution = backend.contribution().unwrap();
    assert_eq!(contribution.files.len(), 2);
}

#[test]
fn migrated_system_has_no_migration() {
    let backend = loaded_from3(None, None, None);
    assert!(backend.migrations().is_empty());
    // Ancien fichier + nouveaux fichiers : l'ancien est ignoré, signalé.
    let fresh = loaded();
    let json = String::from_utf8(
        files::demo_snapshot(&SystemPaths::under_root("/x"))
            .unwrap()
            .settings
            .content
            .unwrap(),
    )
    .unwrap();
    let nix_text = nix::generate_nix(fresh.features());
    let backend = loaded_from3(Some(&json), Some(&nix_text), Some(LEGACY));
    assert!(backend.migrations().is_empty());
    assert!(backend
        .health()
        .iter()
        .any(|i| i.severity == Severity::Warning));
}

#[test]
fn unrecognised_legacy_file_degrades_and_is_left_in_place() {
    let foreign =
        "{ ... }: { services.openssh.enable = false; networking.firewall.enable = true; }";
    let backend = loaded_from3(None, None, Some(foreign));
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(backend.migrations().is_empty());
    assert!(matches!(
        backend.contribution(),
        Err(PanelError::Degraded(_))
    ));
    let broken = loaded_from3(None, None, Some("{ a = ; }"));
    assert!(matches!(broken.availability(), Availability::Degraded(_)));
}

#[test]
fn manual_edit_of_the_generated_file_is_taken_over_with_names_and_disabled_rules() {
    let fresh = loaded();
    let json = String::from_utf8(
        files::demo_snapshot(&SystemPaths::under_root("/x"))
            .unwrap()
            .settings
            .content
            .unwrap(),
    )
    .unwrap();
    // L'utilisateur ajoute le port 8080 à la main.
    let nix_text = nix::generate_nix(fresh.features()).replace(
        "allowedTCPPorts = [ 22 80 443 5900 ];",
        "allowedTCPPorts = [ 22 80 443 5900 8080 ];",
    );
    assert!(nix_text.contains("8080"), "{nix_text}");
    let backend = loaded_from(Some(&json), Some(&nix_text));
    assert_eq!(backend.availability(), Availability::Available);
    assert!(backend.has_pending_changes());
    let rules = backend.features().rules.items();
    assert!(rules.iter().any(|r| r.name == "TCP 8080"));
    assert!(
        rules.iter().any(|r| r.name == "Écran déporté (é à ç)"),
        "noms gardés"
    );
    assert!(
        rules.iter().any(|r| !r.enabled),
        "la règle désactivée est gardée"
    );
    assert!(backend
        .health()
        .iter()
        .any(|i| i.severity == Severity::Info));
}

#[test]
fn reformatted_file_is_just_regenerated() {
    let fresh = loaded();
    let json = String::from_utf8(
        files::demo_snapshot(&SystemPaths::under_root("/x"))
            .unwrap()
            .settings
            .content
            .unwrap(),
    )
    .unwrap();
    let nix_text = format!("{}\n\n", nix::generate_nix(fresh.features()));
    let backend = loaded_from(Some(&json), Some(&nix_text));
    assert!(backend.has_pending_changes());
    assert_eq!(backend.features().rules.items().len(), 6);
    assert!(backend
        .features()
        .rules
        .items()
        .iter()
        .all(|r| !r.name.starts_with("TCP ")));
}

#[test]
fn unreadable_files_degrade_the_panel() {
    let future = r#"{"panel": "firewall", "data_version": 99, "generated": {}, "settings": {}}"#;
    let cases = [
        (Some("{"), None),
        (Some(future), None),
        (None, Some("{ ... }: { services.x.enable = true; }\n")),
        (None, Some("{ a = ; }")),
    ];
    for (settings, nix) in cases {
        let backend = loaded_from(settings, nix);
        assert!(
            matches!(backend.availability(), Availability::Degraded(_)),
            "{settings:?} {nix:?}"
        );
        assert!(matches!(
            backend.contribution(),
            Err(PanelError::Degraded(_))
        ));
    }

    // `.nix` modifié à la main et incompréhensible : jamais écrasé.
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
    assert!(backend.features().rules.settings().is_none());
    assert!(matches!(
        backend.contribution(),
        Err(PanelError::Degraded(_))
    ));
}

#[test]
fn add_presets_creates_rules_once() {
    let mut backend = loaded_from(None, None);
    let ids = vec![
        "ssh".to_owned(),
        "kde-connect".to_owned(),
        "ghost".to_owned(),
    ];
    assert_eq!(backend.add_presets(&ids), 2);
    assert_eq!(backend.add_presets(&ids), 0, "déjà présents");
    assert_eq!(
        backend.features().presets.settings().unwrap().applied,
        ["ssh", "kde-connect"]
    );
    let json_contribution = backend.contribution().unwrap();
    let nix_text = written(&json_contribution, nix::NIX_FILE);
    assert!(nix_text.contains("from = 1714;"), "{nix_text}");
}
