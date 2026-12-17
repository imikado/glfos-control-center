//! Tests internes du panneau : contrat de `PanelBackend` (§4.3), sans E/S,
//! sur le corpus de `tests/corpus/` (catalogues et fichiers réels anonymisés).

use super::*;
use glfos_core::SystemPaths;
use glfos_panel_api::{ExpectedFile, FileOp, RebuildMode};

macro_rules! corpus {
    ($path:literal) => {
        include_str!(concat!("../../../../tests/corpus/", $path))
    };
}

const CATALOG: &str = corpus!("customizer-catalog/catalog.json");
const ADVANCED: &str = corpus!("customizer-catalog/advanced-without-accounts.json");
const FLAKE: &str = corpus!("flake/glfos-schema2-main.nix");
const CUSTOMIZED: &str = corpus!("customized/glf-customizer-0.3-real-advanced.nix");
const STATE: &str = corpus!("customizer-state/v1-real-advanced.nix");

fn ports(mode: RunMode) -> Ports {
    let mut ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
    ports.mode = mode;
    ports
}

/// Fichiers lus : `None` = absent.
struct Files<'a> {
    catalog: Option<&'a str>,
    advanced: Option<&'a str>,
    customized: Option<&'a str>,
    state: Option<&'a str>,
    flake: Option<&'a str>,
}

impl Default for Files<'static> {
    fn default() -> Self {
        Files {
            catalog: Some(CATALOG),
            advanced: Some(ADVANCED),
            customized: Some(CUSTOMIZED),
            state: Some(STATE),
            flake: Some(FLAKE),
        }
    }
}

fn snapshot(files: &Files<'_>) -> Snapshot {
    let mut s = files::demo_snapshot(&SystemPaths::under_root("/nonexistent")).unwrap();
    let set = |file: &mut files::ReadFile, content: Option<&str>| {
        file.content = content.map(|c| c.as_bytes().to_vec());
        file.expected = ExpectedFile::from_content(file.content.as_deref());
    };
    set(&mut s.customized, files.customized);
    set(&mut s.state, files.state);
    set(&mut s.flake, files.flake);
    s.catalog.content = files.catalog.map(|c| c.as_bytes().to_vec());
    s.advanced.content = files.advanced.map(|c| c.as_bytes().to_vec());
    s
}

fn loaded_from(files: &Files<'_>) -> Backend {
    let mut backend = backend(&ports(RunMode::System));
    backend.on_loaded(Loaded::new(snapshot(files))).unwrap();
    backend
}

fn loaded() -> Backend {
    loaded_from(&Files::default())
}

fn region_body(contribution: &Contribution) -> String {
    contribution
        .files
        .iter()
        .find_map(|op| match op {
            FileOp::EditRegion { content, .. } => Some(content.clone()),
            _ => None,
        })
        .unwrap()
}

/// Contenu de l'état durable une fois les `EditKeys` appliqués à `base`.
fn state_after(contribution: &Contribution, base: Option<&str>) -> String {
    let mut text = base.unwrap_or_default().to_owned();
    let mut seen = false;
    for op in &contribution.files {
        if let FileOp::EditKeys {
            path,
            section,
            set,
            remove,
            ..
        } = op
        {
            assert_eq!(path.as_str(), "glf-customizer-state.nix");
            text = glfos_nix::statekeys::edit_keys(&text, *section, set, remove).unwrap();
            seen = true;
        }
    }
    assert!(seen, "no EditKeys on the state file");
    assert!(!contribution.files.iter().any(
        |op| matches!(op, FileOp::Write { path, .. } if path.as_str() == "glf-customizer-state.nix")
    ));
    text
}

fn written(contribution: &Contribution, name: &str) -> String {
    contribution
        .files
        .iter()
        .find_map(|op| match op {
            FileOp::Write { path, content, .. } if path.as_str() == name => Some(content.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no write of {name}"))
}

#[test]
fn descriptor_is_valid_and_manages_no_glf_apps_file() {
    DESCRIPTOR.check().unwrap();
    assert_eq!(descriptor().id, "customization");
    assert!(DESCRIPTOR.managed_files.is_empty());
    assert!(privileged_handler().is_none());
}

#[test]
fn not_loaded_contributes_nothing() {
    let backend = backend(&ports(RunMode::System));
    assert!(!backend.has_pending_changes());
    assert!(backend.contribution().unwrap().is_empty());
}

#[test]
fn demo_data_loads_and_has_nothing_to_apply() {
    let mut backend = backend(&ports(RunMode::Demo));
    let data = backend.load_job()().unwrap();
    backend.on_loaded(data).unwrap();
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    assert!(backend.contribution().unwrap().is_empty());
    assert_eq!(backend.features().profile.choice().current(), "standard");
    assert!(backend.features().advanced.choices().available());
}

#[test]
fn the_real_corpus_loads_with_its_stored_choices() {
    let backend = loaded();
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    let f = backend.features();
    assert_eq!(f.profile.choice().current(), "mini");
    assert_eq!(f.desktop.choice().current(), "gnome");
    assert_eq!(f.channel.choice().current(), Some("main"));
    assert_eq!(f.advanced.choices().mode(), Some(true));
    assert_eq!(
        f.advanced.choices().choice("plymouth-theme"),
        Some("rising")
    );
    for feature in f.all() {
        assert!(!feature.has_pending_changes(), "{}", feature.name());
        assert!(feature.validate().is_empty(), "{}", feature.name());
    }
}

#[test]
fn an_application_change_edits_the_managed_region_and_the_state() {
    let mut backend = loaded();
    backend.features_mut().modules.set_group("gaming", true);
    assert!(backend.has_pending_changes());
    assert!(!backend.pending_summary().is_empty());
    let contribution = backend.contribution().unwrap();
    assert_eq!(contribution.rebuild, RebuildMode::Switch);
    let body = region_body(&contribution);
    assert!(body.contains("glf.features.gaming.enable = lib.mkForce true;"));
    // Le mode avancé connu est réécrit tel quel.
    assert!(body.contains("glf.boot.plymouth.theme = lib.mkForce \"rising\";"));
    let state = state_after(&contribution, Some(STATE));
    assert!(state.contains("format = \"glf-customizer-state-v1\";"));
    assert!(state.contains("\"mode\" = true;"));
}

#[test]
fn desktop_and_channel_changes_need_a_boot_rebuild() {
    let mut backend = loaded();
    assert!(backend.features_mut().desktop.select("plasma"));
    assert_eq!(backend.contribution().unwrap().rebuild, RebuildMode::Boot);
    backend.discard();
    assert!(!backend.has_pending_changes());

    assert!(backend.features_mut().channel.select("testing"));
    let contribution = backend.contribution().unwrap();
    assert_eq!(contribution.rebuild, RebuildMode::Boot);
    // Seul le flake change : pas de réécriture de customized.nix.
    assert_eq!(contribution.files.len(), 1);
    let flake = written(&contribution, "flake.nix");
    assert!(flake.contains("ref=testing"));
    assert!(flake.starts_with("# GLF-FLAKE-SCHEMA: 2"));
}

#[test]
fn a_boot_entry_of_the_advanced_mode_needs_a_boot_rebuild() {
    let mut backend = loaded();
    assert!(backend
        .features_mut()
        .advanced
        .set_value("update-level", "balanced"));
    assert_eq!(backend.contribution().unwrap().rebuild, RebuildMode::Switch);
    assert!(backend
        .features_mut()
        .advanced
        .set_value("plymouth-theme", "rising"));
    let value = backend
        .features()
        .advanced
        .choices()
        .choice("plymouth-theme");
    assert_eq!(value, Some("rising"));
}

#[test]
fn changing_the_profile_restarts_from_its_presets() {
    let mut backend = loaded();
    assert!(!backend.set_profile("nope"));
    assert!(backend.set_profile("studio"));
    assert!(backend.has_pending_changes());
    let summary = backend.pending_summary();
    assert!(summary.iter().any(|c| c.summary.starts_with("Profile:")));
    let body = region_body(&backend.contribution().unwrap());
    assert!(body.contains("glf.profile = \"studio\";"));
    backend.discard();
    assert_eq!(backend.features().profile.choice().current(), "mini");
    assert!(!backend.has_pending_changes());
}

#[test]
fn written_files_are_read_back_unchanged() {
    let mut backend = loaded();
    backend.set_profile("standard");
    backend
        .features_mut()
        .modules
        .set_app("internet", "firefox", false);
    let contribution = backend.contribution().unwrap();
    let mut customized = CUSTOMIZED.to_owned();
    for op in &contribution.files {
        if let FileOp::EditRegion { content, .. } = op {
            customized = glfos_nix::regions::replace(
                &customized,
                glfos_nix::regions::RegionKind::Managed,
                &glfos_nix::regions::render(glfos_nix::regions::RegionKind::Managed, content),
            )
            .unwrap();
        }
    }
    let state = state_after(&contribution, Some(STATE));
    let reread = loaded_from(&Files {
        customized: Some(&customized),
        state: Some(&state),
        ..Files::default()
    });
    assert!(!reread.has_pending_changes());
    assert_eq!(reread.features().profile.choice().current(), "standard");
    assert!(!reread
        .features()
        .modules
        .set()
        .app_enabled("internet", "firefox"));
    // Le nom de la machine et les comptes de l'état ne sont pas touchés.
    assert!(state.contains("plymouth-theme"));
}

#[test]
fn a_fresh_system_creates_both_files() {
    let mut backend = loaded_from(&Files {
        customized: None,
        state: None,
        ..Files::default()
    });
    assert!(!backend.has_pending_changes());
    backend.features_mut().desktop.select("plasma");
    let contribution = backend.contribution().unwrap();
    let customized = written(&contribution, "customized.nix");
    assert!(customized.contains("glf.environment.type = lib.mkForce \"plasma\";"));
    assert!(customized.contains("{ lib, options, ... }:"));
    assert!(state_after(&contribution, None).contains("desktop = \"plasma\";"));
}

#[test]
fn unreadable_or_future_files_degrade_the_panel() {
    let future = corpus!("customizer-state/v2-future-format.nix");
    let missing = corpus!("customizer-state/missing-format.nix");
    for files in [
        Files {
            state: Some(future),
            ..Files::default()
        },
        Files {
            state: Some(missing),
            ..Files::default()
        },
        Files {
            catalog: Some("{ not json"),
            ..Files::default()
        },
    ] {
        let backend = loaded_from(&files);
        assert!(matches!(backend.availability(), Availability::Degraded(_)));
        assert!(matches!(
            backend.contribution(),
            Err(PanelError::Degraded(_))
        ));
        assert!(!backend.has_pending_changes());
    }
}

#[test]
fn without_a_catalog_the_panel_is_hidden() {
    let backend = loaded_from(&Files {
        catalog: None,
        ..Files::default()
    });
    assert!(matches!(backend.availability(), Availability::Hidden(_)));
}

#[test]
fn a_broken_advanced_catalog_only_hides_the_advanced_mode() {
    let backend = loaded_from(&Files {
        advanced: Some("{ not json"),
        ..Files::default()
    });
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.features().advanced.choices().available());
    assert!(!backend.health().is_empty());
}

#[test]
fn a_customized_file_that_cannot_be_edited_blocks_the_application() {
    let own_config = "{ lib, options, ... }:\n{\n  config.services.x.enable = true;\n  # >>> glf-customizer managed >>>\n  # <<< glf-customizer managed <<<\n}\n";
    let mut backend = loaded_from(&Files {
        customized: Some(own_config),
        ..Files::default()
    });
    assert!(backend
        .health()
        .iter()
        .any(|i| i.message.contains("`config`")));
    backend.features_mut().modules.set_group("gaming", true);
    assert!(backend.validate().is_err());
    assert!(matches!(
        backend.contribution(),
        Err(PanelError::Invalid(_))
    ));
}

#[test]
fn settings_added_by_hand_are_kept_in_a_valid_module() {
    let hand = corpus!("customized/hand-edited-outside-region-foreign-imports.nix");
    let mut backend = loaded_from(&Files {
        customized: Some(hand),
        state: None,
        ..Files::default()
    });
    assert_eq!(backend.features().profile.choice().current(), "studio");
    backend.features_mut().modules.set_group("gaming", true);
    let contribution = backend.contribution().unwrap();
    let body = region_body(&contribution);
    assert!(!body.contains("config = lib.mkMerge"));
    assert!(body.contains("  glf.profile = \"studio\";\n"));
}

#[test]
fn a_no_markers_file_is_completed_not_replaced() {
    // Le corpus règle déjà `glf.profile` hors région : refusé, la clé est nommée
    // (BUG-TEST-13-001), le fichier n'est pas touché.
    let no_markers = corpus!("customized/no-markers.nix");
    let mut backend = loaded_from(&Files {
        customized: Some(no_markers),
        state: None,
        ..Files::default()
    });
    backend.features_mut().desktop.select("plasma");
    let errors = backend.validate().unwrap_err();
    assert!(format!("{errors:?}").contains("glf.profile"));
    // Sans réglage qui recoupe la région : complété, le reste est conservé.
    let mut backend = loaded_from(&Files {
        customized: Some("{ lib, ... }:\n{\n  services.flatpak.enable = true;\n}\n"),
        state: None,
        ..Files::default()
    });
    backend.features_mut().desktop.select("plasma");
    let customized = written(&backend.contribution().unwrap(), "customized.nix");
    assert!(customized.contains("services.flatpak.enable = true;\n"));
    assert!(customized.contains(">>> glf-customizer managed >>>"));
}

#[test]
fn load_failure_degrades_and_never_empties() {
    let mut backend = loaded();
    backend.on_load_failed(PanelError::Read {
        path: "/etc/nixos/customized.nix".into(),
        message: "permission denied".into(),
    });
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(!backend.health().is_empty());
    assert!(!backend.is_ready());
}

#[test]
fn another_panel_can_edit_the_state_file_in_the_same_plan() {
    use glfos_panel_api::{KeyValue, StateSection};
    let mut backend = loaded();
    backend.features_mut().modules.set_group("gaming", true);
    let contribution = backend.contribution().unwrap();
    let mine: Vec<&FileOp> = contribution
        .files
        .iter()
        .filter(|op| op.path().as_str() == "glf-customizer-state.nix")
        .collect();
    assert!(!mine.is_empty());
    let expected = mine[0].expected().clone();
    assert!(mine.iter().all(|op| op.expected() == &expected));
    // Un autre panneau (À propos) change le nom de la machine dans le même plan.
    let other = FileOp::EditKeys {
        path: mine[0].path().clone(),
        section: StateSection::Advanced,
        set: [("hostname".to_owned(), KeyValue::Text("salon".to_owned()))].into(),
        remove: vec![],
        expected,
    };
    let mut ops: Vec<FileOp> = contribution.files.clone();
    ops.push(other);
    let both = Contribution {
        files: ops,
        ..contribution
    };
    let state = state_after(&both, Some(STATE));
    assert!(state.contains("\"hostname\" = \"salon\";"), "{state}");
    assert!(state.contains("\"gaming.enable\" = true;"), "{state}");
}

/// BUG-QA-01-005 : la fenêtre affiche `health()` ; chaque message doit y être
/// une seule fois (le panneau n'a pas de groupe « Notes » propre).
#[test]
fn an_unreadable_customized_file_is_reported_once() {
    let backend = loaded_from(&Files {
        customized: Some("this is { not nix"),
        ..Files::default()
    });
    let health = backend.health();
    let count = health
        .iter()
        .filter(|i| i.message.contains("customized.nix is not understood"))
        .count();
    assert_eq!(count, 1, "{health:?}");
    for (n, issue) in health.iter().enumerate() {
        assert!(
            !health[n + 1..].contains(issue),
            "message répété : {issue:?}"
        );
    }
}
