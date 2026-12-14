//! Parité avec glf-customizer, partie Personnalisation : `application/state.rs`
//! (profil, applications, mode avancé), `domain/advanced.rs`, `domain/catalog.rs`
//! et `infrastructure/apply.rs::argv_is_unchanged_while_the_mode_was_never_known`.
//! Les lignes de `TEST_PARITY.md` correspondantes sont citées en tête de chaque test.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;

use common::*;
use glfos_panel_api::{FileOp, PanelBackend, RebuildMode};

/// Corps de la région gérée écrite : `EditRegion` si elle existe, sinon dans le fichier complet.
fn region(b: &glfos_panel_customization::Backend) -> String {
    for op in b.contribution().unwrap().files {
        match op {
            FileOp::EditRegion { content, .. } => return content,
            FileOp::Write { path, content, .. } if path.as_str() == CUSTOMIZED => {
                return glfos_nix::regions::body(&content, glfos_nix::regions::RegionKind::Managed)
                    .unwrap()
                    .to_owned()
            }
            _ => {}
        }
    }
    panic!("aucune région écrite")
}

/// application/state.rs::profile_app_defaults_are_applied
#[test]
fn profile_app_defaults_are_applied() {
    let mut b = load(&tree_with(None, None));
    assert!(b.set_profile("studio"));
    let catalog =
        glfos_customized::Catalog::parse(&corpus_text("customizer-catalog/catalog.json")).unwrap();
    for group in catalog.profile_groups("studio") {
        for app in catalog.groups[&group].apps.keys() {
            assert_eq!(
                b.features().modules.set().app_enabled(&group, app),
                catalog.profile_app_default("studio", &group, app),
                "{group}.{app}"
            );
        }
    }
    // Un groupe hors du profil n'a aucune application active.
    if let Some(off) = catalog
        .groups
        .keys()
        .find(|g| !catalog.profile_groups("studio").contains(g))
    {
        assert!(!b.features().modules.set().group_enabled(off));
    }
}

/// application/state.rs::active_group_apps_are_written_explicitly
#[test]
fn active_group_apps_are_written_explicitly() {
    let mut b = load(&tree_with(None, None));
    b.features_mut().modules.set_group("gaming", true);
    let body = region(&b);
    let catalog =
        glfos_customized::Catalog::parse(&corpus_text("customizer-catalog/catalog.json")).unwrap();
    for app in catalog.groups["gaming"].apps.keys() {
        assert!(
            body.contains(&format!(
                "glf.features.gaming.apps.{app}.enable = lib.mkForce"
            )),
            "application {app} non écrite explicitement"
        );
    }
    // Le groupe lui-même n'est écrit que s'il diffère du profil.
    let in_profile = catalog
        .profile_groups("standard")
        .iter()
        .any(|g| g == "gaming");
    assert_eq!(
        body.contains("glf.features.gaming.enable = lib.mkForce true;"),
        !in_profile
    );
}

/// application/state.rs::saved_selections_survive_catalog_default_changes
#[test]
fn saved_selections_survive_catalog_default_changes() {
    // Un choix enregistré (région + état) est relu tel quel même si le catalogue a changé de défaut.
    let t = tree_with(
        Some("customized/glf-customizer-0.3-real-advanced.nix"),
        Some("customizer-state/v1-real-advanced.nix"),
    );
    let mut catalog: serde_json::Value =
        serde_json::from_str(&corpus_text("customizer-catalog/catalog.json")).unwrap();
    // Le catalogue publie maintenant le défaut inverse pour freetube.
    catalog["groups"]["internet"]["apps"]["freetube"]["default"] = serde_json::json!(true);
    let t = t.with_system_file("/etc/glf/customizer/catalog.json", catalog.to_string());
    let b = load(&t);
    // Le fichier enregistré dit `freetube = false` explicitement.
    assert!(!b
        .features()
        .modules
        .set()
        .app_enabled("internet", "freetube"));
    assert!(!b.has_pending_changes());
}

/// application/state.rs::old_persisted_app_override_keeps_priority
#[test]
fn old_persisted_app_override_keeps_priority_over_the_profile() {
    let b = load(&tree());
    let set = b.features().modules.set();
    // `mini` n'active pas ces applications par défaut, la région 0.3 les a explicitement : la région gagne.
    assert!(set.app_enabled("communication", "discord"));
    assert!(set.app_enabled("printing", "impression-epson"));
    assert!(!set.app_enabled("printing", "impression-hp"));
}

/// application/state.rs::advanced_state_is_ignored_without_catalog
#[test]
fn advanced_state_is_ignored_without_catalog() {
    let t = tree_full(
        Some("customized/glf-customizer-0.3-real-advanced.nix"),
        Some("customizer-state/v1-real-advanced.nix"),
        None,
    );
    let b = load(&t);
    assert!(!b.features().advanced.choices().available());
    assert_eq!(b.features().advanced.choices().mode(), None);
    assert!(!b.has_pending_changes());
    assert!(b.contribution().unwrap().is_empty());
}

/// application/state.rs::advanced_state_keeps_only_valid_choices
#[test]
fn advanced_state_keeps_only_valid_choices() {
    let state = corpus_text("customizer-state/v1-real-advanced.nix").replace(
        "\"plymouth-theme\" = \"rising\";",
        "\"plymouth-theme\" = \"not-a-theme\";\n    \"ghost-entry\" = \"x\";",
    );
    let t = tree().with_file(STATE, state);
    let b = load(&t);
    // Une valeur hors des choix est écartée : la valeur par défaut du catalogue s'affiche.
    assert_ne!(
        b.features().advanced.choices().choice("plymouth-theme"),
        Some("not-a-theme")
    );
    assert!(!b
        .features()
        .advanced
        .choices()
        .current()
        .values
        .contains_key("ghost-entry"));
}

/// application/state.rs::unchecking_puts_choices_asleep_or_forgets_an_untouched_mode
#[test]
fn unchecking_puts_choices_asleep_or_forgets_an_untouched_mode() {
    // Mode connu : décocher met les choix en sommeil (la porte passe à false, les valeurs restent dans l'état).
    let mut b = load(&tree());
    b.features_mut().advanced.set_mode(false);
    assert_eq!(b.features().advanced.choices().mode(), Some(false));
    let c = b.contribution().unwrap();
    let body = region(&b);
    assert!(body.contains("glf.advanced.enable = lib.mkForce false;"));
    assert!(
        body.contains("glf.boot.plymouth.theme"),
        "une entrée persistante reste écrite : {body}"
    );
    let state = c.files.iter().find_map(|o| match o {
        FileOp::Write { path, content, .. } if path.as_str() == STATE => Some(content.clone()),
        _ => None,
    });
    assert!(state.unwrap().contains("\"plymouth-theme\""));

    // Mode jamais connu, sans choix : cocher puis décocher n'écrit rien.
    let mut b = load(&tree_with(
        Some("customized/glf-customizer-0.2-real-catalog-backup.nix"),
        None,
    ));
    assert_eq!(b.features().advanced.choices().mode(), None);
    b.features_mut().advanced.set_mode(true);
    b.features_mut().advanced.set_mode(false);
    assert_eq!(b.features().advanced.choices().mode(), None);
    assert!(!b.has_pending_changes());
    assert!(b.contribution().unwrap().is_empty());
}

/// application/state.rs::nothing_is_sent_while_the_mode_was_never_known
/// et apply.rs::argv_is_unchanged_while_the_mode_was_never_known
#[test]
fn nothing_advanced_is_written_while_the_mode_was_never_known() {
    let mut b = load(&tree_with(
        Some("customized/glf-customizer-0.2-real-catalog-backup.nix"),
        None,
    ));
    assert_eq!(b.features().advanced.choices().mode(), None);
    b.set_profile("standard");
    let body = region(&b);
    assert!(!body.contains("glf.advanced"), "{body}");
    assert!(!body.contains("# advanced"));
    let c = b.contribution().unwrap();
    let state = c.files.iter().find_map(|o| match o {
        FileOp::Write { path, content, .. } if path.as_str() == STATE => Some(content.clone()),
        _ => None,
    });
    assert!(!state.unwrap().contains("advanced"));
}

/// domain/advanced.rs::startup_animation_stays_written_and_requires_a_restart
/// et boot_is_required_only_by_a_changed_boot_entry (côté panneau : mode de reconstruction)
#[test]
fn boot_entry_changes_need_a_boot_rebuild_and_switch_entries_do_not() {
    let mut b = load(&tree());
    assert!(b
        .features_mut()
        .advanced
        .set_value("update-level", "discreet"));
    assert_eq!(b.contribution().unwrap().rebuild, RebuildMode::Switch);
    assert!(b
        .features_mut()
        .advanced
        .set_value("plymouth-theme", "pulsar"));
    assert_eq!(b.contribution().unwrap().rebuild, RebuildMode::Boot);
    // Revenir à la valeur chargée annule l'obligation de redémarrer.
    assert!(b
        .features_mut()
        .advanced
        .set_value("plymouth-theme", "rising"));
    assert_eq!(b.contribution().unwrap().rebuild, RebuildMode::Switch);
}

/// domain/advanced.rs::writer_never_receives_a_value_outside_the_choices
#[test]
fn a_value_outside_the_choices_is_refused() {
    let mut b = load(&tree());
    assert!(!b
        .features_mut()
        .advanced
        .set_value("update-level", "turbo\"; evil = \""));
    assert!(
        !b.features_mut().advanced.set_value("hostname", "glf-host"),
        "le nom de machine est géré par À propos"
    );
    assert!(!b.features_mut().advanced.set_value("nope", "x"));
    assert!(!b.has_pending_changes());
}

/// domain/advanced.rs::region_assignments_follow_the_checkbox
#[test]
fn region_assignments_follow_the_checkbox() {
    let mut b = load(&tree());
    b.features_mut()
        .advanced
        .set_value("update-level", "discreet");
    assert!(region(&b).contains("glf.update.level = lib.mkForce \"discreet\";"));
    b.features_mut().advanced.set_mode(false);
    assert!(!region(&b).contains("glf.update.level"));
}

/// domain/catalog.rs::unknown_future_catalog_fields_are_ignored (côté panneau : le panneau se charge)
#[test]
fn a_catalog_with_unknown_future_fields_loads() {
    let mut catalog: serde_json::Value =
        serde_json::from_str(&corpus_text("customizer-catalog/catalog.json")).unwrap();
    catalog["futureThing"] = serde_json::json!([1, 2]);
    let t = tree().with_system_file("/etc/glf/customizer/catalog.json", catalog.to_string());
    assert!(load(&t).is_ready());
}
