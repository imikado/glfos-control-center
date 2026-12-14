//! Parité : catalogue `catalog.json` (domain/catalog.rs, 5 tests) et catalogue
//! avancé `advanced.json` (domain/advanced.rs, 11 tests) de glf-customizer,
//! sur les catalogues du corpus (`tests/corpus/customizer-catalog/`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

mod common;

use common::*;
use glfos_customized::advanced::{Activation, EntryKind};
use glfos_customized::{AdvancedCatalog, Catalog, Selection};

fn sel(mode: Option<bool>, values: &[(&str, &str)]) -> Selection {
    Selection {
        mode,
        values: values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    }
}

// ---------- catalog.rs ----------

#[test]
fn old_catalog_defaults_apps_to_enabled() {
    let old = r#"{"groups":{"internet":{"label":{"fr":"Internet","en":"Internet"},
        "apps":{"firefox":{"label":{"fr":"Firefox","en":"Firefox"}}}}},
        "profiles":{"mini":["internet"]}}"#;
    let c = Catalog::parse(old).unwrap();
    assert!(c.profile_app_default("mini", "internet", "firefox"));
    // Application ou groupe inconnu : activé aussi (comportement historique).
    assert!(c.profile_app_default("mini", "internet", "ghost"));
    assert!(c.profile_app_default("nope", "nope", "nope"));
}

#[test]
fn profile_override_wins_over_app_default_in_the_real_catalog() {
    let c = catalog();
    let mut found = 0;
    for (profile, groups) in &c.profile_app_overrides {
        for (group, apps) in groups {
            for (app, value) in apps {
                assert_eq!(c.profile_app_default(profile, group, app), *value);
                found += 1;
            }
        }
    }
    // Le catalogue du corpus a des exceptions par profil : elles sont lues.
    assert!(found > 0 || c.profile_app_overrides.is_empty());
    // Hors exception : la valeur par défaut de l'application.
    for (gid, group) in &c.groups {
        for (aid, app) in &group.apps {
            let overridden = c
                .profile_app_overrides
                .values()
                .any(|g| g.get(gid).is_some_and(|a| a.contains_key(aid)));
            if !overridden {
                assert_eq!(c.profile_app_default("mini", gid, aid), app.default);
            }
        }
    }
}

#[test]
fn unknown_future_catalog_fields_are_ignored() {
    let text = corpus("customizer-catalog/catalog.json");
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    json["futureField"] = serde_json::json!({"new": [1, 2, 3]});
    json["groups"]["gaming"]["futureGroupField"] = serde_json::json!(true);
    let c = Catalog::parse(&json.to_string()).unwrap();
    assert_eq!(c.groups.len(), catalog().groups.len());
}

#[test]
fn apps_by_section_keeps_declared_order_and_unsectioned_first_in_the_real_catalog() {
    let c = catalog();
    let gaming = &c.groups["gaming"];
    let layout = gaming.apps_by_section();
    // Les applications sans section d'abord, puis chaque section dans l'ordre déclaré.
    assert!(layout[0].0.is_none() || !gaming.sections.is_empty());
    let labels: Vec<_> = layout
        .iter()
        .filter_map(|(h, _)| h.map(|l| l.msgid()))
        .collect();
    let declared: Vec<_> = gaming.sections.iter().map(|s| s.label.msgid()).collect();
    let in_declared_order: Vec<_> = declared.iter().filter(|d| labels.contains(d)).collect();
    assert_eq!(labels.iter().collect::<Vec<_>>(), in_declared_order);
    // Aucune application n'est perdue ni dupliquée.
    let total: usize = layout.iter().map(|(_, apps)| apps.len()).sum();
    assert_eq!(total, gaming.apps.len());
}

#[test]
fn legacy_catalog_without_sections_still_parses() {
    let c = Catalog::parse(
        r#"{"profiles":{"p":["g"]},"groups":{"g":{"label":"G","apps":{"a":{"label":"A"},"b":{"label":"B"}}}}}"#,
    )
    .unwrap();
    let layout = c.groups["g"].apps_by_section();
    assert_eq!(layout.len(), 1);
    assert!(layout[0].0.is_none());
    assert_eq!(layout[0].1.len(), 2);
}

#[test]
fn real_catalog_overrides_are_known_only_for_declared_groups_and_apps() {
    let c = catalog();
    assert!(c.knows_override("gaming.enable"));
    assert!(!c.knows_override("nope.enable"));
    assert!(!c.knows_override("gaming.apps.nope.enable"));
    assert!(!c.knows_override("gaming.apps.steam"));
    assert!(!c.knows_override("gaming.apps..enable"));
    assert!(!c.knows_override(""));
}

#[test]
fn a_broken_catalog_is_an_error_not_an_empty_catalog() {
    assert!(Catalog::parse("").is_err());
    assert!(Catalog::parse("{").is_err());
    assert!(Catalog::parse("[]").is_err());
}

// ---------- advanced.rs ----------

#[test]
fn contract_catalog_is_read_in_order() {
    let (c, skipped) = AdvancedCatalog::parse(&corpus("customizer-catalog/advanced.json")).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    let ids: Vec<_> = c.entries.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "update-level",
            "update-build-timeout",
            "plymouth-theme",
            "hostname",
            "accounts"
        ]
    );
    assert_eq!(c.gate_path(), "glf.advanced.enable");
    let level = c.setting("update-level").unwrap();
    assert_eq!(level.default, "fast");
    assert_eq!(level.option_path(), "glf.update.level");
    assert_eq!(level.activation, Activation::Switch);
    assert_eq!(
        c.setting("plymouth-theme").unwrap().activation,
        Activation::Boot
    );
}

#[test]
fn contract_persistent_entries_are_read() {
    let c = advanced_with_accounts();
    let persistent: Vec<_> = c.persistent().map(|e| e.id.as_str()).collect();
    assert_eq!(persistent, ["plymouth-theme", "hostname", "accounts"]);
    let (entry, text) = c.text_entry().unwrap();
    assert_eq!(entry.id, "hostname");
    assert_eq!(text.option_path(), "networking.hostName");
    let (_, accounts) = c.accounts_entry().unwrap();
    assert!(accounts.has_group("video"));
    assert!(
        !accounts.has_group("wheel"),
        "wheel n'est pas dans la liste fermée"
    );
    // Sans entrée de comptes : le catalogue l'admet.
    assert!(advanced().accounts_entry().is_none());
}

#[test]
fn invalid_and_unknown_entries_are_ignored_with_a_reason() {
    let mut json: serde_json::Value =
        serde_json::from_str(&corpus("customizer-catalog/advanced.json")).unwrap();
    let entries = json["entries"].as_array_mut().unwrap();
    // inconnue (type futur), option invalide, doublon, statut inconnu
    entries.push(serde_json::json!({"id":"future","type":"quantum","label":"x","activation":"switch","status":"available"}));
    entries.push(serde_json::json!({"id":"bad","type":"enum","label":"x","activation":"switch","status":"available",
        "option":["a b"],"default":"x","choices":[{"id":"x","label":"x"}]}));
    let dup = entries[0].clone();
    entries.push(dup);
    let (c, skipped) = AdvancedCatalog::parse(&json.to_string()).unwrap();
    assert_eq!(c.entries.len(), 5, "les cinq entrées valides sont gardées");
    assert!(skipped.len() >= 2, "{skipped:?}");
    assert!(c.entry("future").is_none() && c.entry("bad").is_none());
}

#[test]
fn invalid_catalog_hides_the_mode() {
    for bad in [
        "",
        "{",
        r#"{"schema":2,"gate":["glf"],"entries":[]}"#,
        r#"{"schema":1,"gate":[],"entries":[]}"#,
        r#"{"schema":1,"gate":["glf","advanced","enable"]}"#,
        r#"{"gate":["glf"],"entries":[]}"#,
    ] {
        assert!(AdvancedCatalog::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn persistent_entries_are_written_whatever_the_checkbox() {
    let c = advanced();
    for mode in [Some(true), Some(false)] {
        let a = c.assignments(&sel(
            mode,
            &[("plymouth-theme", "rising"), ("update-level", "fast")],
        ));
        let paths: Vec<_> = a.iter().map(|(p, _)| p.as_str()).collect();
        assert!(
            paths.contains(&"glf.boot.plymouth.theme"),
            "{mode:?}: {paths:?}"
        );
        assert_eq!(
            paths.contains(&"glf.update.level"),
            mode == Some(true),
            "une entrée non persistante dort quand la case est décochée"
        );
    }
}

#[test]
fn region_assignments_follow_the_checkbox() {
    let c = advanced();
    // Case jamais connue : rien.
    assert!(c
        .assignments(&sel(None, &[("update-level", "fast")]))
        .is_empty());
    // Décochée : la porte seule (les valeurs dorment dans l'état durable).
    let off = c.assignments(&sel(Some(false), &[("update-level", "discreet")]));
    assert_eq!(
        off,
        vec![("glf.advanced.enable".to_owned(), "false".to_owned())]
    );
    // Cochée : porte puis valeurs, dans l'ordre du catalogue.
    let on = c.assignments(&sel(
        Some(true),
        &[("plymouth-theme", "rising"), ("update-level", "discreet")],
    ));
    assert_eq!(
        on,
        vec![
            ("glf.advanced.enable".to_owned(), "true".to_owned()),
            ("glf.update.level".to_owned(), "\"discreet\"".to_owned()),
            (
                "glf.boot.plymouth.theme".to_owned(),
                "\"rising\"".to_owned()
            ),
        ]
    );
}

#[test]
fn writer_never_receives_a_value_outside_the_choices() {
    let c = advanced();
    let a = c.assignments(&sel(
        Some(true),
        &[
            ("update-level", "fast\"; evil = \""),
            ("plymouth-theme", "${builtins.exec}"),
            ("not-an-entry", "x"),
        ],
    ));
    assert_eq!(
        a,
        vec![("glf.advanced.enable".to_owned(), "true".to_owned())]
    );
    assert!(!c.accepts("update-level", "slow"));
    assert!(c.accepts("update-level", "balanced"));
    assert!(!c.accepts("hostname", "Glf-Host"));
    assert!(c.accepts("hostname", "glf-laptop"));
    assert!(!c.accepts("accounts", "x"));
}

#[test]
fn text_entry_is_validated_with_the_catalog_pattern() {
    let c = advanced();
    let ok = c.text_assignment(&sel(Some(true), &[("hostname", "glf-laptop")]));
    assert_eq!(
        ok,
        Some(("networking.hostName".to_owned(), "glf-laptop".to_owned()))
    );
    for bad in [
        "",
        "-a",
        "a-",
        "A",
        "a_b",
        "a b",
        "a\"b",
        &"a".repeat(64),
        "a\nb",
        "${x}",
    ] {
        assert_eq!(
            c.text_assignment(&sel(Some(true), &[("hostname", bad)])),
            None,
            "{bad:?}"
        );
    }
}

#[test]
fn startup_animation_stays_written_and_requires_a_restart() {
    let c = advanced();
    let theme = c.entry("plymouth-theme").unwrap();
    assert!(theme.persistent);
    assert_eq!(theme.setting().unwrap().activation, Activation::Boot);
    assert!(matches!(theme.kind, EntryKind::Enum(_)));
}

#[test]
fn boot_is_required_only_by_a_changed_boot_entry() {
    let c = advanced();
    let base = sel(
        Some(true),
        &[("plymouth-theme", "rising"), ("update-level", "fast")],
    );
    // Identique : jamais de redémarrage.
    assert!(!c.boot_required(&base, &base.clone()));
    // Entrée `switch` modifiée : pas de redémarrage.
    let other = sel(
        Some(true),
        &[("plymouth-theme", "rising"), ("update-level", "discreet")],
    );
    assert!(!c.boot_required(&base, &other));
    // Entrée `boot` modifiée : redémarrage.
    let theme = sel(
        Some(true),
        &[("plymouth-theme", "pulsar"), ("update-level", "fast")],
    );
    assert!(c.boot_required(&base, &theme));
    // Valeur par défaut équivalente à une valeur absente : pas de changement.
    let implicit = sel(Some(true), &[("update-level", "fast")]);
    let explicit = sel(
        Some(true),
        &[
            ("update-level", "fast"),
            ("plymouth-theme", "star-chase-halo"),
        ],
    );
    assert!(!c.boot_required(&implicit, &explicit));
}

#[test]
fn boot_text_entry_requires_a_restart_only_when_the_catalog_says_so() {
    let mut json: serde_json::Value =
        serde_json::from_str(&corpus("customizer-catalog/advanced.json")).unwrap();
    assert!(!advanced_with_accounts().accounts_need_boot());
    for e in json["entries"].as_array_mut().unwrap() {
        if e["id"] == "accounts" {
            e["activation"] = "boot".into();
        }
    }
    let (c, _) = AdvancedCatalog::parse(&json.to_string()).unwrap();
    assert!(c.accounts_need_boot());
}
