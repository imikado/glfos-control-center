//! Comportement du panneau Personnalisation sur le corpus : relecture sans
//! modification, bogues hérités non reproduits, états `Hidden`/`Degraded`,
//! aller-retour par le pipeline, état durable partagé.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;

use common::*;
use glfos_panel_api::{Availability, PanelBackend, RebuildMode};
use glfos_panel_testkit::{insta, snapshot};

// ---------- relecture sans modification ----------

#[test]
fn every_corpus_pair_loads_and_has_nothing_to_apply() {
    let customized = [
        "glf-customizer-0.1-flat-region",
        "glf-customizer-0.2-real-catalog-backup",
        "glf-customizer-0.3-real-advanced",
        "glf-customizer-0.3-persistent-hostname-accounts",
        "glf-customizer-0.3.0-region-hostname-accounts",
    ];
    for name in customized {
        for state in [None, Some("customizer-state/v1-real-advanced.nix")] {
            let t = tree_with(Some(&format!("customized/{name}.nix")), state);
            let b = load(&t);
            assert!(b.is_ready(), "{name}: {:?}", b.availability());
            assert!(!b.has_pending_changes(), "{name}");
            assert!(b.contribution().unwrap().is_empty(), "{name}");
            assert!(b.validate().is_ok(), "{name}");
        }
    }
}

#[test]
fn reselecting_the_current_values_changes_nothing() {
    let mut b = load(&tree());
    // `set_profile` repart des préréglages du profil, comme glf-customizer (l'interface ne l'appelle
    // qu'à un changement de profil) : on ne le rappelle pas ici.
    let desktop = b.features().desktop.choice().current().to_owned();
    assert!(b.features_mut().desktop.select(&desktop));
    b.features_mut().channel.select("main");
    // Aucune opération parasite : rien à écrire, aucun redémarrage.
    let c = b.contribution().unwrap();
    assert!(c.files.is_empty(), "{:?}", c.files);
}

#[test]
fn a_state_with_an_application_unknown_to_the_catalog_keeps_it() {
    // Retour arrière : un état plus récent connaît une application que ce catalogue ignore.
    let t = tree_with(
        None,
        Some("customizer-state/v1-escaped-values-unknown-app.nix"),
    );
    let mut b = load(&t);
    b.features_mut().modules.set_group("internet", true);
    let c = b.contribution().unwrap();
    let state = state_after(&t, &c).unwrap();
    assert!(
        state.contains("\"future-group.apps.unknown-app.enable\" = true;"),
        "clé inconnue perdue :\n{state}"
    );
}

// ---------- états du panneau ----------

#[test]
fn without_a_catalog_the_panel_is_hidden_and_contributes_nothing() {
    let t = glfos_panel_testkit::NixosTree::fresh_install();
    let b = load(&t);
    assert!(matches!(b.availability(), Availability::Hidden(_)));
    assert!(b.contribution().unwrap().is_empty());
}

#[test]
fn a_future_state_format_degrades_the_panel_and_nothing_is_written() {
    let t = tree_with(
        Some("customized/glf-customizer-0.3-real-advanced.nix"),
        Some("customizer-state/v2-future-format.nix"),
    );
    let b = load(&t);
    assert!(matches!(b.availability(), Availability::Degraded(_)));
    assert!(!b.health().is_empty());
    assert!(b.contribution().is_err(), "jamais un état vide silencieux");
}

#[test]
fn a_state_without_format_degrades_the_panel() {
    let t = tree_with(None, Some("customizer-state/missing-format.nix"));
    assert!(matches!(load(&t).availability(), Availability::Degraded(_)));
}

#[test]
fn a_broken_advanced_catalog_only_hides_the_advanced_mode() {
    let t = tree_full(
        Some("customized/glf-customizer-0.3-real-advanced.nix"),
        Some("customizer-state/v1-real-advanced.nix"),
        Some("customizer-state/v2-future-format.nix"), // pas du JSON
    );
    let b = load(&t);
    assert!(b.is_ready());
    assert!(!b.features().advanced.choices().available());
    assert!(!b.health().is_empty(), "une remarque est signalée");
}

// ---------- bogues hérités non reproduits, vus du panneau ----------

#[test]
fn a_file_without_markers_is_completed_not_replaced() {
    let t = tree_with(Some("customized/no-markers.nix"), None).edited(CUSTOMIZED, |s| {
        s.replace("glf.profile = \"mini\";", "services.flatpak.enable = true;")
    });
    let mut b = load(&t);
    b.features_mut().modules.set_group("internet", true);
    let out = applied(&t, &b.contribution().unwrap());
    let text = out.get_str(CUSTOMIZED).unwrap();
    assert!(text.contains("services.flatpak.enable = true;"), "{text}");
    assert!(text.contains("# >>> glf-customizer managed >>>"));
}

#[test]
fn a_module_that_defines_config_blocks_the_application_with_a_message() {
    let t = tree().with_file(
        CUSTOMIZED,
        "{ lib, options, ... }:\n{\n  config.services.x.enable = true;\n}\n",
    );
    let mut b = load(&t);
    b.set_profile("standard");
    let errors = b.validate().unwrap_err();
    assert!(!errors.is_empty());
    assert!(b.contribution().is_err());
    // Rien n'est écrit, le fichier de l'utilisateur est intact.
    assert_eq!(
        t.get_str(CUSTOMIZED).unwrap(),
        "{ lib, options, ... }:\n{\n  config.services.x.enable = true;\n}\n"
    );
}

#[test]
fn crlf_and_missing_final_newline_are_kept_through_the_panel() {
    let crlf = "{ lib, options, ... }:\r\n{\r\n  services.flatpak.enable = true;\r\n  # >>> glf-customizer managed >>>\r\n  glf.profile = \"mini\";\r\n  # <<< glf-customizer managed <<<\r\n}";
    let t = tree().with_file(CUSTOMIZED, crlf);
    let mut b = load(&t);
    b.set_profile("studio");
    let c = b.contribution().unwrap();
    let out = applied(&t, &c).get_str(CUSTOMIZED).unwrap();
    assert!(out.starts_with("{ lib, options, ... }:\r\n{\r\n  services.flatpak.enable = true;\r\n"));
    assert!(out.ends_with("<<<\n}"), "{out:?}");
}

#[test]
fn hand_settings_outside_the_region_give_a_valid_module() {
    let t = tree_with(
        Some("customized/hand-edited-outside-region-foreign-imports.nix"),
        None,
    );
    let mut b = load(&t);
    b.features_mut().modules.set_group("gaming", true);
    let out = applied(&t, &b.contribution().unwrap())
        .get_str(CUSTOMIZED)
        .unwrap();
    assert!(out.contains("environment.systemPackages = [ pkgs.htop ];"));
    assert!(!out.contains("config = lib.mkMerge"));
    glfos_nix::NixDocument::parse(&out).unwrap();
}

// ---------- aller-retour par le pipeline ----------

#[test]
fn applied_changes_are_read_back_and_the_second_application_is_empty() {
    let t = tree();
    let mut b = load(&t);
    b.set_profile("standard");
    b.features_mut()
        .modules
        .set_app("internet", "firefox", false);
    b.features_mut().desktop.select("plasma");
    b.features_mut()
        .advanced
        .set_value("update-level", "discreet");
    let c = b.contribution().unwrap();
    assert_eq!(c.rebuild, RebuildMode::Boot);
    let after = applied(&t, &c);

    let again = load(&after);
    assert!(!again.has_pending_changes());
    assert_eq!(again.features().profile.choice().current(), "standard");
    assert_eq!(again.features().desktop.choice().current(), "plasma");
    assert!(!again
        .features()
        .modules
        .set()
        .app_enabled("internet", "firefox"));
    assert_eq!(
        again.features().advanced.choices().choice("update-level"),
        Some("discreet")
    );
    assert!(again.contribution().unwrap().is_empty());
}

#[test]
fn the_channel_change_only_touches_flake_nix() {
    let t = tree();
    let mut b = load(&t);
    assert!(b.features_mut().channel.select("testing"));
    let c = b.contribution().unwrap();
    assert_eq!(c.rebuild, RebuildMode::Boot);
    let out = applied(&t, &c);
    assert_eq!(out.get_str(CUSTOMIZED), t.get_str(CUSTOMIZED));
    assert_eq!(out.get_str(STATE), t.get_str(STATE));
    assert!(out.get_str(FLAKE).unwrap().contains("testing"));
    assert!(load(&out).features().channel.choice().current() == Some("testing"));
}

#[test]
fn the_state_keys_of_the_other_panels_are_kept() {
    // Nom de machine et comptes sont gérés par À propos et Utilisateurs : Personnalisation les recopie.
    let t = tree_with(
        Some("customized/glf-customizer-0.3-persistent-hostname-accounts.nix"),
        Some("customizer-state/v1-advanced-accounts-hostname.nix"),
    );
    let before = glfos_customized::state::parse_state(&t.get_str(STATE).unwrap()).unwrap();
    assert!(!before.advanced.values.is_empty());
    let mut b = load(&t);
    b.set_profile("standard");
    let c = b.contribution().unwrap();
    let state = glfos_customized::state::parse_state(&state_after(&t, &c).unwrap()).unwrap();
    for key in ["hostname", "accounts"] {
        assert_eq!(
            state.advanced.values.get(key),
            before.advanced.values.get(key),
            "clé {key} de l'état durable modifiée par Personnalisation"
        );
    }
    // La région persistante de customized.nix n'est jamais touchée par ce panneau.
    let out = applied(&t, &c).get_str(CUSTOMIZED).unwrap();
    let persistent = |s: &str| {
        glfos_nix::regions::body(s, glfos_nix::regions::RegionKind::Persistent).map(str::to_owned)
    };
    assert_eq!(
        persistent(&out),
        persistent(&t.get_str(CUSTOMIZED).unwrap())
    );
}

#[test]
fn discard_returns_to_the_loaded_state() {
    let mut b = load(&tree());
    b.set_profile("studio");
    b.features_mut().channel.select("testing");
    b.features_mut().advanced.set_mode(false);
    assert!(b.has_pending_changes());
    b.discard();
    assert!(!b.has_pending_changes());
    assert!(b.contribution().unwrap().is_empty());
}

// ---------- snapshots ----------

#[test]
fn snapshots_of_the_files_written() {
    snapshot::settings().bind(|| {
        let t = tree();
        let mut b = load(&t);
        b.set_profile("studio");
        b.features_mut().modules.set_group("gaming", true);
        b.features_mut()
            .advanced
            .set_value("update-level", "balanced");
        let c = b.contribution().unwrap();
        let out = applied(&t, &c);
        insta::assert_snapshot!("customized-after-change", out.get_str(CUSTOMIZED).unwrap());
        insta::assert_snapshot!("state-after-change", out.get_str(STATE).unwrap());
    });
}

#[test]
fn snapshot_of_a_fresh_install() {
    snapshot::settings().bind(|| {
        let t = tree_with(None, None);
        let mut b = load(&t);
        b.set_profile("mini");
        b.features_mut().desktop.select("plasma");
        let out = applied(&t, &b.contribution().unwrap());
        insta::assert_snapshot!("customized-fresh", out.get_str(CUSTOMIZED).unwrap());
        insta::assert_snapshot!("state-fresh", out.get_str(STATE).unwrap());
    });
}

#[test]
fn a_setting_defined_by_hand_and_by_the_region_blocks_the_application() {
    // BUG-TEST-13-001 : `no-markers.nix` règle `glf.profile` ; la région l'écrirait en double.
    let t = tree_with(Some("customized/no-markers.nix"), None);
    let mut b = load(&t);
    b.features_mut().modules.set_group("internet", true);
    let errors = b.validate().unwrap_err();
    assert!(errors
        .iter()
        .any(|e| format!("{e:?}").contains("glf.profile")));
    assert!(b.contribution().is_err());
}

/// BUG-QA-01-008 : le panneau dégradé dit pourquoi (la fenêtre affiche seule
/// le message, le panneau n'a plus de page propre).
#[test]
fn a_degraded_state_says_why_it_cannot_be_read() {
    let t = tree_with(None, Some("customizer-state/missing-format.nix"));
    let b = load(&t);
    let issues = b.health();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(
        issues[0].message,
        "glf-customizer-state.nix has no readable format line"
    );

    let bad =
        corpus_text("customizer-state/v1-real-advanced.nix").replacen("= true;", "= maybe;", 1);
    let t = tree_with(None, None).with_file(STATE, bad);
    let issues = load(&t).health();
    assert_eq!(
        issues[0].message,
        "glf-customizer-state.nix contains a line the Control Center does not understand"
    );
}
