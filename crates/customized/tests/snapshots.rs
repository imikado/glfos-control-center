//! Snapshots `insta` du texte écrit par la crate, sur un jeu d'entrées
//! représentatif. Chaque snapshot est aussi vérifié par `nix-instantiate --parse`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

mod common;

use common::*;
use glfos_customized::accounts::{Accounts, ManagedAccount};
use glfos_customized::state::{parse_state, render_state, HOSTNAME_OPTION};
use glfos_customized::writer::{managed_body, persistent_body, ManagedInput, Style};
use glfos_customized::Selection;
use glfos_panel_testkit::{insta, snapshot};

fn snap(name: &str, text: &str) {
    snapshot::settings().bind(|| insta::assert_snapshot!(name, text));
}

fn check(name: &str, text: &str) {
    assert_parses(text);
    assert_nix_valid(text);
    snap(name, text);
}

fn accounts() -> Accounts {
    let mut a = Accounts::default();
    a.managed.insert(
        "alice".into(),
        ManagedAccount {
            description: "Alice \"A\" ${Example}".into(),
            admin: true,
            groups: ["video".to_owned(), "audio".to_owned()].into(),
        },
    );
    a.managed.insert(
        "bob".into(),
        ManagedAccount {
            description: "Bob Zoé".into(),
            admin: false,
            groups: ["lp".to_owned()].into(),
        },
    );
    a.extra_groups
        .insert("glfuser".into(), ["dialout".to_owned()].into());
    a
}

#[test]
fn fresh_install_standard() {
    let ov = overrides(&[
        ("communication.apps.discord.enable", true),
        ("gaming.enable", false),
        ("office.enable", true),
    ]);
    check(
        "fresh-install-standard",
        &write_managed(None, "standard", "plasma", &ov, &[]).unwrap(),
    );
}

#[test]
fn advanced_mode_on_and_off() {
    let c = advanced();
    let on = Selection {
        mode: Some(true),
        values: [
            ("plymouth-theme".to_owned(), "rising".to_owned()),
            ("update-level".to_owned(), "discreet".to_owned()),
        ]
        .into(),
    };
    let off = Selection {
        mode: Some(false),
        ..on.clone()
    };
    check(
        "advanced-on",
        &write_managed(None, "mini", "gnome", &[], &c.assignments(&on)).unwrap(),
    );
    check(
        "advanced-off",
        &write_managed(None, "mini", "gnome", &[], &c.assignments(&off)).unwrap(),
    );
}

#[test]
fn persistent_region_with_hostname_and_accounts() {
    let base = write_managed(None, "mini", "gnome", &[], &[]).unwrap();
    let body = persistent_body(Some((HOSTNAME_OPTION, "glf-laptop")), &accounts()).unwrap();
    check(
        "persistent-hostname-accounts",
        &write_persistent(&base, Some(&body)).unwrap(),
    );
}

#[test]
fn flat_form_next_to_hand_settings() {
    let input = ManagedInput {
        profile: "studio",
        desktop: "gnome",
        overrides: &overrides(&[("gaming.enable", true)]),
        advanced: &[],
    };
    snap("managed-body-flat", &managed_body(&input, Style::Flat));
    snap(
        "managed-body-classic",
        &managed_body(&input, Style::Classic),
    );
}

#[test]
fn existing_files_after_a_rewrite() {
    let hand = corpus("customized/hand-edited-outside-region-foreign-imports.nix");
    check(
        "hand-edited-rewritten",
        &write_managed(
            Some(&hand),
            "studio",
            "gnome",
            &overrides(&[("gaming.enable", true)]),
            &[],
        )
        .unwrap(),
    );
    let none = corpus("customized/no-markers.nix");
    // Le doublon `glf.profile` du fichier d'origine est le sujet de BUG-TEST-13-001 :
    // on fige ici la forme actuelle sans la valider avec Nix.
    let out = write_managed(Some(&none), "mini", "gnome", &[], &[]).unwrap();
    assert_parses(&out);
    snap("no-markers-rewritten", &out);
}

#[test]
fn durable_state_with_unknown_app_and_escapes() {
    let text = corpus("customizer-state/v1-escaped-values-unknown-app.nix");
    let state = parse_state(&text).unwrap();
    snap("durable-state-escaped", &render_state(&state));
}
