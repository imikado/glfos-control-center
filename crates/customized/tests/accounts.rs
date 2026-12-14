//! Parité : `domain/accounts.rs` de glf-customizer pour ce qui est porté par la
//! crate partagée (motifs de noms, nom de machine, description, `wheel` en tête,
//! valeurs durables, fusion). Les règles de mot de passe et de suppression
//! relèvent du panneau Utilisateurs (`panels/users/core/tests/*.rs.pending`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use glfos_customized::accounts::{
    hash_path, is_account_name, is_description, is_hostname, is_reserved, Accounts, ManagedAccount,
    ADMIN_GROUP, DESCRIPTION_MAX, HASH_DIR,
};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// domain/accounts.rs::names_follow_the_contract_patterns
#[test]
fn names_follow_the_contract_patterns() {
    for ok in ["a", "alice", "_svc", "a-b_c9", &"a".repeat(32)] {
        assert!(is_account_name(ok), "{ok}");
    }
    for bad in [
        "",
        "Alice",
        "9a",
        "-a",
        "a b",
        "a:b",
        "a\"b",
        "a/b",
        "a$",
        "é",
        &"a".repeat(33),
    ] {
        assert!(!is_account_name(bad), "{bad:?}");
    }
    for reserved in [
        "root",
        "nobody",
        "nixbld1",
        "nixbld42",
        "systemd-network",
        "wheel",
    ] {
        assert!(
            is_reserved(reserved) || !is_account_name(reserved) || reserved == "wheel",
            "{reserved}"
        );
    }
    assert!(is_reserved("root") && is_reserved("nixbld3") && is_reserved("systemd-x"));
    assert!(!is_reserved("alice") && !is_reserved("glfuser"));
}

/// domain/accounts.rs::hostname_matches_the_published_pattern
#[test]
fn hostname_matches_the_published_pattern() {
    // Le motif publié par le catalogue avancé est celui de la crate.
    let (_, text) = advanced()
        .text_entry()
        .map(|(e, t)| (e.id.clone(), t.clone()))
        .unwrap();
    for name in ["a", "glf-host", "a1", "0a", &"a".repeat(63)] {
        assert!(is_hostname(name), "{name}");
        assert!(text.accepts(name), "{name}");
    }
    for name in ["", "-a", "a-", "A", "a_b", "a.b", "a b", &"a".repeat(64)] {
        assert!(!is_hostname(name), "{name:?}");
        assert!(!text.accepts(name), "{name:?}");
    }
}

/// domain/accounts.rs::description_and_password_rules (partie description)
#[test]
fn description_rules() {
    assert!(is_description(""));
    assert!(is_description("Alice Example"));
    assert!(is_description("Zoé \"Z\" ${x}"));
    assert!(is_description(&"é".repeat(DESCRIPTION_MAX)));
    assert!(!is_description(&"é".repeat(DESCRIPTION_MAX + 1)));
    for bad in [
        "a:b", "a\nb", "a\rb", "a\tb", "x >>> y", "x <<< y", "\u{0}", "a\u{7f}",
    ] {
        assert!(!is_description(bad), "{bad:?}");
    }
}

/// domain/accounts.rs::admin_comes_first_in_extra_groups
#[test]
fn admin_comes_first_in_extra_groups() {
    let a = ManagedAccount {
        description: String::new(),
        admin: true,
        groups: set(&["video", "audio", "wheel"]),
    };
    assert_eq!(a.extra_groups(), ["wheel", "audio", "video"]);
    let b = ManagedAccount {
        admin: false,
        groups: set(&["video", "wheel"]),
        ..Default::default()
    };
    assert_eq!(
        b.extra_groups(),
        ["video"],
        "wheel n'est jamais donné sans admin"
    );
    assert_eq!(ADMIN_GROUP, "wheel");
}

/// domain/accounts.rs::durable_values_round_trip_through_merge
#[test]
fn durable_values_round_trip_through_merge() {
    let mut accounts = Accounts::default();
    accounts.managed.insert(
        "alice".into(),
        ManagedAccount {
            description: "Alice".into(),
            admin: true,
            groups: set(&["video", "audio"]),
        },
    );
    accounts
        .managed
        .insert("bob".into(), ManagedAccount::default());
    accounts
        .extra_groups
        .insert("glfuser".into(), set(&["dialout", "lp"]));
    let durable = accounts.durable_values();
    assert_eq!(durable["accounts"], "alice,bob");
    assert_eq!(durable["groups.alice"], "audio,video");
    assert_eq!(durable["groups.glfuser"], "dialout,lp");
    assert!(!durable.contains_key("groups.bob"));
    // La région ne porte que les comptes déclarés ; l'état durable remet le reste.
    let region = Accounts {
        managed: accounts.managed.clone(),
        ..Default::default()
    };
    let merged = Accounts::merge(&durable, &region);
    assert_eq!(merged.managed.keys().collect::<Vec<_>>(), ["alice", "bob"]);
    assert_eq!(merged.extra_groups["glfuser"], set(&["dialout", "lp"]));
    assert_eq!(merged.durable_values(), durable);
}

/// domain/accounts.rs::merge_keeps_only_accounts_tracked_and_declared
#[test]
fn merge_keeps_only_accounts_tracked_and_declared() {
    let mut region = Accounts::default();
    for n in ["alice", "ghost"] {
        region.managed.insert(n.into(), ManagedAccount::default());
    }
    // `carol` est suivi mais plus déclaré : il disparaît ; `ghost` est déclaré sans être suivi : gardé tel quel.
    let durable: BTreeMap<String, String> =
        [("accounts".to_owned(), "alice,carol".to_owned())].into();
    let merged = Accounts::merge(&durable, &region);
    assert!(merged.managed.contains_key("alice"));
    assert!(!merged.managed.contains_key("carol") && !merged.untracked.contains_key("carol"));
    assert!(merged.untracked.contains_key("ghost"));
    assert!(merged.declares("alice") && merged.declares("ghost") && !merged.declares("carol"));
    // Un nom invalide dans l'état durable est ignoré.
    let hostile: BTreeMap<String, String> =
        [("accounts".to_owned(), "alice,../etc,a b,\"x\"".to_owned())].into();
    let merged = Accounts::merge(&hostile, &region);
    assert_eq!(merged.managed.keys().collect::<Vec<_>>(), ["alice"]);
}

#[test]
fn the_password_hash_path_cannot_leave_its_directory() {
    assert_eq!(hash_path("alice"), format!("{HASH_DIR}/alice.hash"));
    // Les noms acceptés ne contiennent ni `/` ni `..` : le chemin reste sous HASH_DIR.
    for name in ["alice", "_a", "a-b"] {
        assert!(is_account_name(name));
        assert!(!hash_path(name)[HASH_DIR.len() + 1..].contains('/'));
    }
    for bad in ["..", "../x", "a/b", ".hidden"] {
        assert!(!is_account_name(bad), "{bad}");
    }
}
