//! Parité avec glf-customizer : les 16 scénarios `apply-dry-run` (TEST_PARITY,
//! ligne `glf-customizer/apply-dry-run/*.json`). Les formats de `customized.nix`
//! et de l'état durable sont **inchangés** (spec §6.4) : à partir des fichiers
//! existants du scénario et de l'état final attendu, la crate écrit les mêmes
//! octets que glf-customizer.
//!
//! Le calcul de l'état final à partir des arguments (`--set`, `--advanced-mode`)
//! est celui du panneau Personnalisation (testé dans `panels/customization`) ;
//! ici on part de l'état final de l'ancienne application et on vérifie le texte.
//! Écarts voulus (README de la crate) : `no-markers-replaced` et
//! `hand-edited-region-preserved-outside` ont leur test dédié dans `legacy_bugs.rs`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

mod common;

use common::*;
use glfos_customized::accounts::{is_hostname, Accounts};
use glfos_customized::state::{
    parse_customized, parse_state, region_hostname, render_state, HOSTNAME_OPTION,
};
use glfos_customized::writer::{persistent_body, plan_managed, EditError, ManagedInput};
use glfos_customized::AdvancedCatalog;

const LEGACY: &str = "expected/legacy/glf-customizer/apply-dry-run";
const SCENARIOS: &str = "scenarios/customizer";

/// Écrit `customized.nix` comme le ferait Personnalisation + À propos + Utilisateurs.
fn write_customized(
    existing: Option<&str>,
    final_state: &glfos_customized::State,
    region_state: &glfos_customized::State,
    catalog: Option<&AdvancedCatalog>,
) -> Result<String, EditError> {
    // Les surcharges écrites dans la région sont celles que le panneau a retenues
    // (différentes du défaut du profil) : elles viennent de la région attendue.
    let advanced = catalog
        .map(|c| c.assignments(&region_state.advanced))
        .unwrap_or_default();
    let overrides: Vec<(String, bool)> = region_state
        .overrides
        .iter()
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    let mid = write_managed(
        existing,
        region_state.profile.as_deref().unwrap(),
        region_state.desktop.as_deref().unwrap(),
        &overrides,
        &advanced,
    )?;
    let region_accounts = existing
        .map(|t| parse_customized(t, None).accounts)
        .unwrap_or_default();
    let accounts = Accounts::merge(&final_state.advanced.values, &region_accounts);
    // Sans catalogue avancé (aucun choix avancé porté par l'application), le nom de
    // machine déjà écrit dans la région persistante est recopié.
    let hostname = match catalog {
        Some(c) => c
            .text_assignment(&final_state.advanced)
            .map(|(path, value)| (path, value.trim_matches('"').to_owned())),
        None => existing
            .and_then(region_hostname)
            .map(|name| (HOSTNAME_OPTION.to_owned(), name)),
    };
    let body = persistent_body(
        hostname.as_ref().map(|(p, v)| (p.as_str(), v.as_str())),
        &accounts,
    );
    write_persistent(&mid, body.as_deref())
}

/// Scénarios qui aboutissent (code 0) et dont la sortie est inchangée.
const SAME_BYTES: &[&str] = &[
    "fresh-install-mini",
    "fresh-install-overrides",
    "hostname-set",
    "persistent-region-kept",
    "reapply-real-advanced",
    "reapply-real-without-advanced-args",
    "unknown-app-in-state-kept",
    "upgrade-from-0.1-flat-region",
    "upgrade-from-0.2-backup",
];

#[test]
fn successful_scenarios_write_the_same_bytes_as_glf_customizer() {
    for name in SAME_BYTES {
        let scenario = corpus_json(&format!("{SCENARIOS}/{name}.json"));
        let legacy = corpus_json(&format!("{LEGACY}/{name}.json"));
        assert_eq!(legacy["exit_code"], 0, "{name}");
        let existing = scenario["customized"].as_str().map(corpus);
        let catalog = scenario["advanced"]
            .as_str()
            .map(|p| AdvancedCatalog::parse(&corpus(p)).unwrap().0);

        // Fichier d'état : l'état final de l'ancienne application se relit et se réécrit à l'octet près.
        let state_nix = legacy["state_nix"].as_str().unwrap();
        let final_state = parse_state(state_nix).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            render_state(&final_state),
            state_nix,
            "{name} : état durable"
        );

        let expected_nix = legacy["customized_nix"].as_str().unwrap();
        let region_state = parse_customized(expected_nix, catalog.as_ref());
        let written = write_customized(
            existing.as_deref(),
            &final_state,
            &region_state,
            catalog.as_ref(),
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(written, expected_nix, "{name} : customized.nix");
        assert_parses(&written);
    }
}

#[test]
fn rewriting_without_change_is_a_fixed_point() {
    // Relire puis réécrire sans modification redonne les mêmes octets, pour chaque fichier
    // que glf-customizer a lui-même produit (sorties attendues des scénarios).
    for name in SAME_BYTES {
        let legacy = corpus_json(&format!("{LEGACY}/{name}.json"));
        let text = legacy["customized_nix"].as_str().unwrap();
        let state = parse_customized(text, None);
        let (Some(profile), Some(desktop)) = (state.profile.clone(), state.desktop.clone()) else {
            continue;
        };
        let overrides: Vec<(String, bool)> = state
            .overrides
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        // Les lignes avancées ne sont lues qu'avec le catalogue : on ne rejoue que sans mode avancé.
        if text.contains("# advanced") {
            continue;
        }
        let again = write_managed(Some(text), &profile, &desktop, &overrides, &[]).unwrap();
        assert_eq!(again, text, "{name}");
    }
}

#[test]
fn refused_scenarios_are_refused_before_anything_is_written() {
    let catalog = catalog();

    // unknown-profile-refused (code 2) : profil absent du catalogue.
    let legacy = corpus_json(&format!("{LEGACY}/unknown-profile-refused.json"));
    assert_eq!(legacy["exit_code"], 2);
    assert!(!catalog.profiles.contains_key("gamer-ultra"));
    assert!(catalog.profiles.contains_key("mini"));

    // unknown-override-refused (code 2) : groupe inconnu.
    let legacy = corpus_json(&format!("{LEGACY}/unknown-override-refused.json"));
    assert_eq!(legacy["exit_code"], 2);
    assert!(!catalog.knows_override("nope.apps.evil.enable"));
    assert!(catalog.knows_override("gaming.enable"));

    // hostname-invalid-refused (code 2) : majuscule.
    let legacy = corpus_json(&format!("{LEGACY}/hostname-invalid-refused.json"));
    assert_eq!(legacy["exit_code"], 2);
    assert!(!is_hostname("Glf-Host"));
    assert!(is_hostname("glf-laptop"));
    assert!(!advanced().text_entry().unwrap().1.accepts("Glf-Host"));

    // hostname-refused-foreign-imports (code 2) : `imports` hors région.
    let legacy = corpus_json(&format!("{LEGACY}/hostname-refused-foreign-imports.json"));
    assert_eq!(legacy["exit_code"], 2);
    let existing = corpus("customized/hand-edited-outside-region-foreign-imports.nix");
    let body = persistent_body(Some((HOSTNAME_OPTION, "glf-laptop")), &Accounts::default());
    assert_eq!(
        write_persistent(&existing, body.as_deref()),
        Err(EditError::ForeignImports)
    );

    // future-state-refused (code 1) : état d'un format futur, fichier non touché.
    let legacy = corpus_json(&format!("{LEGACY}/future-state-refused.json"));
    assert_eq!(legacy["exit_code"], 1);
    assert!(parse_state(&corpus("customizer-state/v2-future-format.nix")).is_err());
}

#[test]
fn the_two_scenarios_with_a_deliberate_difference_are_listed() {
    // Garde-fou : tout scénario du corpus est soit identique, soit refusé, soit un écart documenté.
    let documented = [
        "no-markers-replaced",
        "hand-edited-region-preserved-outside",
    ];
    let refused = [
        "future-state-refused",
        "hostname-invalid-refused",
        "hostname-refused-foreign-imports",
        "unknown-override-refused",
        "unknown-profile-refused",
    ];
    let mut all: Vec<String> = SAME_BYTES.iter().map(|s| (*s).to_owned()).collect();
    all.extend(
        documented
            .iter()
            .chain(refused.iter())
            .map(|s| (*s).to_owned()),
    );
    all.sort();
    assert_eq!(all, corpus_names(LEGACY, "json"));
}

#[test]
fn legacy_flat_catalog_plan_is_deterministic() {
    // Même entrée, même plan : pas d'horodatage ni d'ordre de hachage dans le texte écrit.
    let ov = overrides(&[("gaming.enable", true), ("office.enable", false)]);
    let input = ManagedInput {
        profile: "standard",
        desktop: "gnome",
        overrides: &ov,
        advanced: &[],
    };
    let a = plan_managed(None, &input).unwrap();
    let b = plan_managed(None, &input).unwrap();
    assert_eq!(a, b);
}
