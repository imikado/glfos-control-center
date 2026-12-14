//! Propriétés (`proptest`) : écriture de `customized.nix`, fusion des régions
//! de plusieurs panneaux, état durable, comptes.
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
    is_account_name, is_description, is_hostname, is_reserved, Accounts, ManagedAccount,
};
use glfos_customized::state::{
    parse_customized, parse_state, render_state, State, HOSTNAME_OPTION,
};
use glfos_customized::writer::{
    analyze, parse_account_line, persistent_body, plan_managed, plan_persistent, AccountLine,
    ManagedInput,
};
use glfos_panel_testkit::proptest;
use glfos_panel_testkit::proptest::prelude::*;

fn ident() -> impl Strategy<Value = String> {
    // Les mots-clés de Nix (`in`, `if`, `or`…) ne sont pas des segments d'attribut valides.
    "[a-z][a-z0-9-]{0,10}".prop_filter("mot-clé Nix", |s| {
        ![
            "if", "then", "else", "let", "in", "rec", "with", "assert", "inherit", "or",
        ]
        .contains(&s.as_str())
    })
}

fn override_path() -> impl Strategy<Value = String> {
    prop_oneof![
        ident().prop_map(|g| format!("{g}.enable")),
        (ident(), ident()).prop_map(|(g, a)| format!("{g}.apps.{a}.enable")),
    ]
}

fn overrides_strategy() -> impl Strategy<Value = Vec<(String, bool)>> {
    proptest::collection::btree_map(override_path(), any::<bool>(), 0..6)
        .prop_map(|m| m.into_iter().collect())
}

fn account_name() -> impl Strategy<Value = String> {
    "[a-z_][a-z0-9_-]{0,12}".prop_filter("nom valide", |n| is_account_name(n) && !is_reserved(n))
}

fn description() -> impl Strategy<Value = String> {
    // Y compris guillemets, antislash, `${` et accents : tout ce que `is_description` admet.
    "[ -~éèà\"\\\\$\\{\\}]{0,40}".prop_filter("description valide", |d| is_description(d))
}

fn group() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("audio".to_owned()),
        Just("video".to_owned()),
        Just("lp".to_owned()),
        Just("dialout".to_owned()),
        Just("networkmanager".to_owned()),
    ]
}

fn accounts_strategy() -> impl Strategy<Value = Accounts> {
    proptest::collection::btree_map(
        account_name(),
        (
            description(),
            any::<bool>(),
            proptest::collection::btree_set(group(), 0..4),
        ),
        0..4,
    )
    .prop_map(|m| Accounts {
        managed: m
            .into_iter()
            .map(|(n, (description, admin, groups))| {
                (
                    n,
                    ManagedAccount {
                        description,
                        admin,
                        groups,
                    },
                )
            })
            .collect(),
        ..Default::default()
    })
}

/// Un module de départ : fins de ligne, fin de ligne finale, réglages à la main,
/// fonction ou non, au choix.
fn base_module() -> impl Strategy<Value = String> {
    (
        prop_oneof![Just("\n"), Just("\r\n")],
        any::<bool>(),
        proptest::collection::vec(ident(), 0..3),
        any::<bool>(),
    )
        .prop_map(|(eol, final_eol, settings, with_regions)| {
            let mut s = format!("# en-tête{eol}{{ lib, options, ... }}:{eol}{{{eol}");
            for (i, name) in settings.iter().enumerate() {
                s.push_str(&format!("  my.{name}{i}.enable = true;{eol}"));
            }
            if with_regions {
                s.push_str(&format!(
                    "  # >>> glf-customizer managed >>>{eol}  glf.profile = \"old\";{eol}  # <<< glf-customizer managed <<<{eol}"
                ));
            }
            s.push('}');
            if final_eol {
                s.push_str(eol);
            }
            s
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, failure_persistence: None, ..ProptestConfig::default() })]

    /// Un fichier valide + une entrée valide donne toujours du Nix valide, et rien hors région ne bouge.
    #[test]
    fn managed_region_always_gives_valid_nix_and_keeps_the_rest(
        base in base_module(),
        profile in ident(),
        desktop in prop_oneof![Just("gnome"), Just("plasma")],
        ov in overrides_strategy(),
    ) {
        let out = write_managed(Some(&base), &profile, desktop, &ov, &[]).unwrap();
        assert_parses(&out);
        prop_assert_eq!(outside_regions(&out), outside_regions(&base));
        let state = parse_customized(&out, None);
        prop_assert_eq!(state.profile.as_deref(), Some(profile.as_str()));
        prop_assert_eq!(state.desktop.as_deref(), Some(desktop));
        let wanted: BTreeMap<_, _> = ov.iter().cloned().collect();
        prop_assert_eq!(state.overrides, wanted);
    }

    /// Réécrire avec la même entrée ne change plus rien (point fixe).
    #[test]
    fn writing_twice_is_a_fixed_point(
        base in base_module(),
        profile in ident(),
        ov in overrides_strategy(),
    ) {
        let once = write_managed(Some(&base), &profile, "gnome", &ov, &[]).unwrap();
        let twice = write_managed(Some(&once), &profile, "gnome", &ov, &[]).unwrap();
        prop_assert_eq!(once, twice);
    }

    /// Fusion des régions de plusieurs panneaux : l'ordre n'a pas d'importance et aucune région n'en efface une autre.
    #[test]
    fn managed_and_persistent_regions_merge_in_any_order(
        base in base_module(),
        profile in ident(),
        ov in overrides_strategy(),
        host in "[a-z][a-z0-9]{0,10}",
        accounts in accounts_strategy(),
    ) {
        prop_assume!(is_hostname(&host));
        let input = ManagedInput { profile: &profile, desktop: "gnome", overrides: &ov, advanced: &[] };
        let body = persistent_body(Some((HOSTNAME_OPTION, &host)), &accounts).unwrap();

        // Ordre 1 : Personnalisation puis À propos/Utilisateurs.
        let a = plan_managed(Some(&base), &input).unwrap().apply(Some(&base)).unwrap();
        let a = plan_persistent(Some(&a), Some(&body)).unwrap().unwrap().apply(Some(&a)).unwrap();
        // Ordre 2 : l'inverse.
        let b = plan_persistent(Some(&base), Some(&body)).unwrap().unwrap().apply(Some(&base)).unwrap();
        let b = plan_managed(Some(&b), &input).unwrap().apply(Some(&b)).unwrap();

        // Même contenu de région, quel que soit l'ordre (la place des régions peut différer).
        let read = |t: &str| {
            let s = parse_customized(t, None);
            (s.profile, s.desktop, s.overrides, s.accounts.managed, glfos_customized::state::region_hostname(t),
             outside_regions(t))
        };
        prop_assert_eq!(read(&a), read(&b));
        assert_parses(&a);
        assert_parses(&b);
        prop_assert!(analyze(&a).unwrap().has_managed && analyze(&a).unwrap().has_persistent);
        let read_a = read(&a);
        prop_assert_eq!(read_a.4.as_deref(), Some(host.as_str()));
        prop_assert_eq!(read_a.3, accounts.managed);
    }

    /// Réécrire la région persistante sans changer le contenu ne touche pas la région gérée.
    #[test]
    fn persistent_rewrite_keeps_the_managed_region_bytes(
        base in base_module(),
        host in "[a-z][a-z0-9]{0,10}",
    ) {
        prop_assume!(is_hostname(&host));
        let mid = write_managed(Some(&base), "mini", "gnome", &[], &[]).unwrap();
        let body = persistent_body(Some((HOSTNAME_OPTION, &host)), &Accounts::default()).unwrap();
        let out = write_persistent(&mid, Some(&body)).unwrap();
        let managed = |t: &str| glfos_nix::regions::body(t, glfos_nix::regions::RegionKind::Managed).map(str::to_owned);
        prop_assert_eq!(managed(&mid), managed(&out));
    }

    /// Comptes : toute ligne écrite se relit à l'identique, quelle que soit la description admise.
    #[test]
    fn account_lines_round_trip(accounts in accounts_strategy()) {
        let body = persistent_body(None, &accounts);
        let Some(body) = body else { prop_assert!(accounts.is_empty()); return Ok(()); };
        let wrapped = format!("{{ lib, ... }}:\n{{\n  # >>> glf-customizer persistent >>>\n{body}  # <<< glf-customizer persistent <<<\n}}\n");
        assert_parses(&wrapped);
        let read = parse_customized(&wrapped, None);
        prop_assert_eq!(read.accounts.managed, accounts.managed);
    }

    /// Une description admise ne peut jamais sortir de sa chaîne Nix ni imiter un marqueur.
    #[test]
    fn descriptions_cannot_break_the_file(desc in "\\PC{0,70}") {
        if is_description(&desc) {
            let mut accounts = Accounts::default();
            accounts.managed.insert("alice".into(), ManagedAccount { description: desc.clone(), ..Default::default() });
            let body = persistent_body(None, &accounts).unwrap();
            prop_assert!(!body.contains("<<<") && !body.contains(">>>"));
            let wrapped = format!("{{ lib, ... }}:\n{{\n  # >>> glf-customizer persistent >>>\n{body}  # <<< glf-customizer persistent <<<\n}}\n");
            assert_parses(&wrapped);
            let first = body.lines().find(|l| l.trim_start().starts_with("users.users")).unwrap();
            match parse_account_line(first) {
                Some(AccountLine::Managed(_, a)) => prop_assert_eq!(a.description, desc),
                other => prop_assert!(false, "{:?}", other),
            }
        }
    }

    /// État durable : écrire puis relire redonne l'état, et le texte est stable.
    #[test]
    fn durable_state_round_trips(
        profile in proptest::option::of(ident()),
        ov in overrides_strategy(),
        mode in proptest::option::of(any::<bool>()),
        values in proptest::collection::btree_map(ident(), "[ -~]{0,20}", 0..4),
    ) {
        let state = State {
            profile,
            desktop: Some("gnome".into()),
            overrides: ov.into_iter().collect(),
            advanced: glfos_customized::Selection { mode, values },
            ..Default::default()
        };
        let text = render_state(&state);
        let back = parse_state(&text).unwrap();
        prop_assert_eq!(&back.profile, &state.profile);
        prop_assert_eq!(&back.overrides, &state.overrides);
        prop_assert_eq!(back.advanced.mode, state.advanced.mode);
        prop_assert_eq!(&back.advanced.values, &state.advanced.values);
        prop_assert_eq!(render_state(&back), text);
    }

    /// Fusion des comptes : seuls les comptes suivis ET déclarés sont gérés ; rien n'est inventé.
    #[test]
    fn merge_never_invents_or_loses_declared_accounts(
        region in accounts_strategy(),
        tracked in proptest::collection::btree_set(account_name(), 0..4),
    ) {
        let durable: BTreeMap<String, String> = if tracked.is_empty() {
            BTreeMap::new()
        } else {
            [("accounts".to_owned(), tracked.iter().cloned().collect::<Vec<_>>().join(","))].into()
        };
        let merged = Accounts::merge(&durable, &region);
        let declared: BTreeSet<_> = region.managed.keys().cloned().collect();
        let after: BTreeSet<_> = merged.managed.keys().chain(merged.untracked.keys()).cloned().collect();
        prop_assert_eq!(after, declared.clone());
        for name in merged.managed.keys() {
            prop_assert!(tracked.contains(name));
        }
        for name in merged.untracked.keys() {
            prop_assert!(!tracked.contains(name));
        }
    }

    /// Un nom ou un texte hostile n'est jamais accepté puis écrit tel quel.
    #[test]
    fn hostile_names_are_rejected_before_any_write(s in "\\PC{0,40}") {
        if is_hostname(&s) {
            prop_assert!(s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
            prop_assert!(!s.starts_with('-') && !s.ends_with('-') && s.len() <= 63);
        }
        if is_account_name(&s) {
            prop_assert!(!s.contains(['"', '\\', '$', '\n', ' ', ':']));
        }
    }
}

#[test]
fn proptest_inputs_cover_both_line_endings() {
    // Garde-fou : la stratégie de base produit bien des fichiers CRLF sans fin de ligne finale.
    use glfos_panel_testkit::proptest::strategy::{Strategy, ValueTree};
    use glfos_panel_testkit::proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut seen = (false, false, false);
    for _ in 0..200 {
        let t = base_module().new_tree(&mut runner).unwrap().current();
        seen.0 |= t.contains("\r\n");
        seen.1 |= !t.ends_with('\n');
        seen.2 |= t.contains("# >>>");
    }
    assert!(seen.0 && seen.1 && seen.2, "{seen:?}");
}
