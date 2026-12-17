//! Parité avec glf-customizer : lecture de `customized.nix` (versions 0.1 à 0.3)
//! et de `glf-customizer-state.nix`, sur tout le corpus, contre
//! `tests/corpus/expected/legacy/glf-customizer/` (TEST-00).
//! Lignes de `TEST_PARITY.md` : `glf-customizer/parse-customized/*.json` (7),
//! `glf-customizer/parse-state/*.json` (6).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

mod common;

use common::*;
use glfos_customized::state::{
    parse_customized, parse_state, region_hostname, render_state, StateError,
};
use glfos_customized::writer::analyze;

const LEGACY: &str = "expected/legacy/glf-customizer";

#[test]
fn every_customized_file_is_read_like_glf_customizer() {
    let names = corpus_names(&format!("{LEGACY}/parse-customized"), "json");
    assert_eq!(names.len(), 7, "le corpus a changé : {names:?}");
    let catalog = advanced();
    for name in names {
        let expected = corpus_json(&format!("{LEGACY}/parse-customized/{name}.json"));
        let text = corpus(&format!("customized/{name}.nix"));

        let with = parse_customized(&text, Some(&catalog));
        assert_eq!(
            state_json(&with),
            expected["parse_state_with_advanced_catalog"],
            "{name} avec catalogue avancé"
        );
        let without = parse_customized(&text, None);
        assert_eq!(
            state_json(&without),
            expected["parse_state_without_advanced_catalog"],
            "{name} sans catalogue avancé"
        );
        assert_eq!(
            region_hostname(&text),
            expected["region_hostname"].as_str().map(str::to_owned),
            "{name} : nom de machine de la région"
        );
        // Tout fichier du corpus doit être lisible par l'analyse d'écriture,
        // sauf ceux que glf-customizer ne savait pas non plus lire.
        let analysis = analyze(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            analysis.foreign_imports,
            expected["has_foreign_imports"].as_bool().unwrap(),
            "{name} : imports hors région"
        );
    }
}

#[test]
fn without_the_advanced_catalog_the_advanced_lines_are_not_read() {
    // Régression de glf-customizer : « Sans catalogue avancé, l'état avancé est ignoré ».
    let text = corpus("customized/glf-customizer-0.3-real-advanced.nix");
    let state = parse_customized(&text, None);
    assert_eq!(state.advanced.mode, None);
    assert!(state.advanced.values.is_empty());
    let state = parse_customized(&text, Some(&advanced()));
    assert_eq!(state.advanced.mode, Some(true));
}

#[test]
fn every_state_file_is_read_and_rewritten_like_glf_customizer() {
    let names = corpus_names(&format!("{LEGACY}/parse-state"), "json");
    assert_eq!(names.len(), 6, "le corpus a changé : {names:?}");
    for name in names {
        let expected = corpus_json(&format!("{LEGACY}/parse-state/{name}.json"));
        let text = corpus(&format!("customizer-state/{name}.nix"));
        let parsed = parse_state(&text);
        let legacy = &expected["parse_versioned_state"];
        if legacy["ok"].as_bool() != Some(true) {
            let err = parsed.expect_err(&format!("{name} doit être refusé"));
            // Le fichier d'un format futur ou sans format n'est jamais interprété.
            assert!(
                matches!(
                    err,
                    StateError::UnsupportedFormat(_)
                        | StateError::MissingFormat
                        | StateError::InvalidFormat
                ),
                "{name}: {err:?}"
            );
            continue;
        }
        let state = parsed.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(state_json(&state), legacy["state"], "{name}");
        let rendered = render_state(&state);
        assert_eq!(
            rendered,
            legacy["rendered"].as_str().unwrap(),
            "{name} : texte réécrit"
        );
        assert_eq!(
            rendered == text,
            legacy["rendered_is_identical"].as_bool().unwrap(),
            "{name} : identité avec l'entrée"
        );
    }
}

#[test]
fn future_state_is_refused_and_named() {
    let text = corpus("customizer-state/v2-future-format.nix");
    match parse_state(&text) {
        Err(StateError::UnsupportedFormat(f)) => assert_eq!(f, "glf-customizer-state-v2"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        parse_state(&corpus("customizer-state/missing-format.nix")),
        Err(StateError::MissingFormat)
    ));
}

#[test]
fn rendering_a_state_twice_is_stable() {
    for name in corpus_names("customizer-state", "nix") {
        let text = corpus(&format!("customizer-state/{name}.nix"));
        let Ok(state) = parse_state(&text) else {
            continue;
        };
        let once = render_state(&state);
        let again = render_state(&parse_state(&once).unwrap());
        assert_eq!(once, again, "{name}");
    }
}

/// Parité `infrastructure/state.rs::misunderstood_block_is_preserved_verbatim`
/// (REQ-TEST-00-003). Depuis REQ-IMPL-14-001 la réécriture passe par
/// `glfos_nix::statekeys::edit_keys` : modifier une autre section laisse le bloc
/// `advanced` (y compris une ligne de forme inconnue) recopié tel quel.
#[test]
fn misunderstood_block_is_preserved_verbatim() {
    use glfos_nix::statekeys::edit_keys;
    use glfos_panel_api::{KeyValue, StateSection};
    use std::collections::BTreeMap;

    let content = "{\n  format = \"glf-customizer-state-v1\";\n  profile = \"mini\";\n  overrides = {\n    \"internet.enable\" = true;\n  };\n  advanced = {\n    \"mode\" = true;\n    \"scx\" = true;\n    \"future\" = { nested = 1; };\n    \"update-level\" = \"balanced\";\n  };\n}\n";
    let state = parse_state(content).unwrap();
    assert_eq!(state.advanced.mode, Some(true));
    assert_eq!(
        state
            .advanced
            .values
            .get("update-level")
            .map(String::as_str),
        Some("balanced")
    );

    let advanced_block = "  advanced = {\n    \"mode\" = true;\n    \"scx\" = true;\n    \"future\" = { nested = 1; };\n    \"update-level\" = \"balanced\";\n  };\n";
    let set = |k: &str, v: KeyValue| BTreeMap::from([(k.to_owned(), v)]);

    let rewritten = edit_keys(
        content,
        StateSection::Root,
        &set("profile", KeyValue::Text("standard".into())),
        &[],
    )
    .unwrap();
    assert!(rewritten.contains(advanced_block), "{rewritten}");
    assert!(rewritten.contains("  profile = \"standard\";\n"));

    let rewritten = edit_keys(
        content,
        StateSection::Overrides,
        &set("sound.enable", KeyValue::Bool(false)),
        &[],
    )
    .unwrap();
    assert!(rewritten.contains(advanced_block), "{rewritten}");
    assert!(rewritten.contains("    \"sound.enable\" = false;\n"));
}
