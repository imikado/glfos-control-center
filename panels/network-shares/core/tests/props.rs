//! Propriétés : aller-retour de `settings.json`, entrées arbitraires jamais
//! acceptées en Nix invalide ni en injection, relecture stable des options.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

mod common;

use common::*;
use glfos_nix::NixDocument;
use glfos_panel_api::PanelBackend;
use glfos_panel_network_shares::local::domain::{problems as local_problems, Access, LocalShare};
use glfos_panel_network_shares::local::infrastructure::read as read_server;
use glfos_panel_network_shares::remote::domain::{
    problems, MountBehavior, RemoteShare, IMPOSED_OPTIONS,
};
use glfos_panel_network_shares::remote::infrastructure::read as read_client;
use glfos_panel_network_shares::shared::{credentials_path_problem, SambaUser};
use glfos_panel_testkit::proptest::prelude::*;
use glfos_panel_testkit::strategies::{nix_hostile_string, printable_hostile_string, user_name};
use glfos_panel_testkit::NixosTree;

fn arb_remote() -> impl Strategy<Value = RemoteShare> {
    (
        printable_hostile_string(),
        printable_hostile_string(),
        printable_hostile_string(),
        prop::option::of(any::<u32>()),
        prop::option::of(any::<u32>()),
        any::<bool>(),
        any::<bool>(),
        prop::collection::vec(printable_hostile_string(), 0..3),
        (
            "([0-9]{1,4}[smh]?)?",
            "([0-9]{1,4}[smh]?)?",
            "([0-9]{1,4}[smh]?)?",
        ),
    )
        .prop_map(
            |(mount, label, address, uid, gid, boot, desktop, extra, (a, b, c))| {
                let mut s = RemoteShare::new(
                    format!("/m{mount}"),
                    format!("L{label}"),
                    format!("//h{address}/s"),
                );
                s.uid = uid;
                s.gid = gid;
                s.behavior = if boot {
                    MountBehavior::Boot
                } else {
                    MountBehavior::OnAccess
                };
                s.show_on_desktop = desktop;
                s.extra_options = extra;
                s.idle_timeout = a;
                s.device_timeout = b;
                s.mount_timeout = c;
                s
            },
        )
}

fn arb_local() -> impl Strategy<Value = LocalShare> {
    (
        "[A-Za-z0-9._-]([A-Za-z0-9 ._-]{0,12}[A-Za-z0-9._-])?",
        printable_hostile_string(),
        printable_hostile_string(),
        prop_oneof![Just(String::new()), user_name()],
        any::<bool>(),
        0u8..3,
        user_name(),
        prop::collection::vec(user_name(), 0..3),
    )
        .prop_map(|(name, path, comment, owner, ro, kind, account, users)| {
            let access = match kind {
                0 => Access::Guest,
                1 => Access::Users { users },
                _ => Access::Dedicated {
                    account: SambaUser::new(account).unwrap(),
                },
            };
            let mut s = LocalShare::new(name, format!("/{path}"), access);
            s.comment = comment;
            s.read_only = ro;
            s.force_user = owner;
            s
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Un partage accepté par la validation donne un Nix valide, relu à l'identique.
    #[test]
    fn accepted_remote_shares_give_valid_nix_and_round_trip(share in arb_remote()) {
        prop_assume!(problems(&share).is_empty());
        let base = NixosTree::fresh_install();
        let mut b = load(&base);
        b.features_mut().remote.add(share.clone()).unwrap();
        let tree = apply(&base, &b);
        let nix = tree.get_str(NIX).unwrap();
        prop_assert!(NixDocument::parse(&nix).is_ok(), "{nix}");
        // Pas d'injection : exactement un montage, pas de réglage étranger.
        let parsed = read_client(&nix).unwrap();
        prop_assert!(parsed.foreign.is_empty(), "{:?}", parsed.foreign);
        prop_assert_eq!(parsed.shares.len(), 1);
        prop_assert_eq!(&parsed.shares[0].mount_path, &share.mount_path);
        prop_assert_eq!(&parsed.shares[0].address, &share.address);
        // Aller-retour de settings.json par le panneau.
        let again = load(&tree);
        prop_assert_eq!(again.features().remote.items(), &[share][..]);
        prop_assert!(!again.has_pending_changes());
    }

    #[test]
    fn accepted_local_shares_give_valid_nix_and_round_trip(share in arb_local()) {
        prop_assume!(local_problems(&share).is_empty());
        // Un compte déjà pris par le système est refusé : évite alice, etc.
        let base = NixosTree::fresh_install();
        let mut b = load(&base);
        let pw = share.dedicated_account().map(|_| secrecy::SecretString::from("pw".to_owned()));
        prop_assume!(b.features_mut().local.add(share.clone(), pw).is_ok());
        let tree = apply(&base, &b);
        let nix = tree.get_str(SERVER).unwrap();
        prop_assert!(NixDocument::parse(&nix).is_ok(), "{nix}");
        let parsed = read_server(&nix).unwrap();
        prop_assert!(parsed.foreign.is_empty(), "{:?}", parsed.foreign);
        prop_assert_eq!(parsed.shares.len(), 1);
        let again = load(&tree);
        prop_assert_eq!(again.features().local.items(), &[share][..]);
        prop_assert!(!again.has_pending_changes());
    }

    /// Les validations ne paniquent jamais, et un partage accepté n'a aucun
    /// caractère de contrôle.
    #[test]
    fn validation_never_panics_and_refuses_control_characters(
        text in nix_hostile_string(),
        other in any::<String>(),
    ) {
        let remote = RemoteShare::new(text.clone(), other.clone(), format!("//{text}/{other}"));
        let local = LocalShare::new(text.clone(), other.clone(), Access::Guest);
        let _ = credentials_path_problem(&text);
        if problems(&remote).is_empty() {
            prop_assert!(![&remote.mount_path, &remote.label, &remote.address]
                .iter().any(|s| s.chars().any(char::is_control)));
        }
        if local_problems(&local).is_empty() {
            prop_assert!(![&local.name, &local.path].iter().any(|s| s.chars().any(char::is_control)));
        }
    }

    /// Relire les options écrites est un point fixe : jamais de doublons.
    #[test]
    fn options_are_a_fixed_point_of_read_and_write(share in arb_remote()) {
        let once = RemoteShare::new(&share.mount_path, &share.label, &share.address)
            .with_options(&share.options());
        let twice = RemoteShare::new(&share.mount_path, &share.label, &share.address)
            .with_options(&once.options());
        prop_assert_eq!(once.options(), twice.options());
        for imposed in IMPOSED_OPTIONS {
            prop_assert_eq!(once.options().iter().filter(|o| *o == imposed).count(), 1);
        }
    }

    /// Le JSON des entités fait l'aller-retour pour toute valeur.
    #[test]
    fn entities_survive_json(remote in arb_remote(), local in arb_local()) {
        let r: RemoteShare = serde_json::from_value(serde_json::to_value(&remote).unwrap()).unwrap();
        prop_assert_eq!(r, remote);
        let l: LocalShare = serde_json::from_value(serde_json::to_value(&local).unwrap()).unwrap();
        prop_assert_eq!(l, local);
    }

    /// Un fichier d'identifiants accepté n'est jamais sous /etc/nixos.
    #[test]
    fn accepted_credentials_paths_are_never_under_etc_nixos(text in nix_hostile_string()) {
        if credentials_path_problem(&text).is_none() && !text.trim().is_empty() {
            let t = text.trim();
            prop_assert!(t != "/etc/nixos" && !t.starts_with("/etc/nixos/"));
            prop_assert!(!t.starts_with("/nix/store"));
        }
    }
}
