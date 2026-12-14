//! Suite de contrat complète du panneau (spec §8.2) avec ses fixtures :
//! modification de partages, mot de passe de compte dédié (secret), migration
//! v0 de glfos-nix-samba. Demande `[dev-dependencies] glfos-panel-testkit` :
//! REQ-TEST-12-001.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use glfos_panel_network_shares::local::domain::{Access, LocalShare};
use glfos_panel_network_shares::remote::domain::RemoteShare;
use glfos_panel_network_shares::shared::SambaUser;
use glfos_panel_testkit::contract::Check;
use glfos_panel_testkit::NixosTree;

fn suite() -> glfos_panel_testkit::ContractSuite<glfos_panel_network_shares::Backend> {
    glfos_panel_testkit::ContractSuite::new(
        glfos_panel_network_shares::descriptor(),
        glfos_panel_network_shares::backend,
    )
    .handler(glfos_panel_network_shares::privileged_handler())
    .edit(|b| {
        let mut share = RemoteShare::new("/media/contract", "Contract", "//nas.example/contract");
        share.credentials = "/etc/samba/credentials/contract".into();
        share.uid = Some(1000);
        // Fixe l'état : appliqué deux fois, même résultat.
        if b.features()
            .remote
            .items()
            .iter()
            .all(|s| s.mount_path != share.mount_path)
        {
            let _ = b.features_mut().remote.add(share);
        }
        let local = LocalShare::new("Contract", "/srv/contract", Access::Guest);
        if b.features()
            .local
            .items()
            .iter()
            .all(|s| s.name != local.name)
        {
            let _ = b.features_mut().local.add(local, None);
        }
    })
    .secret(|b, password| {
        let share = LocalShare::new(
            "Secret",
            "/srv/secret",
            Access::Dedicated {
                account: SambaUser::new("contract-account").unwrap(),
            },
        );
        let _ = b.features_mut().local.add(share, Some(password));
    })
    .legacy(
        "glfos-nix-samba",
        NixosTree::fresh_install()
            .with_corpus_file(
                "customConfig/samba.nix",
                "samba/nix-samba-generated-remote-shares.nix",
            )
            .unwrap()
            .with_corpus_file("customConfig/samba_setup.nix", "samba/samba_setup.nix")
            .unwrap()
            .with_corpus_file(
                "customConfig/samba-server.nix",
                "samba/nix-samba-generated-server-dedicated-user.nix",
            )
            .unwrap()
            .with_corpus_file(
                "customConfig/default.nix",
                "customConfig-default/legacy-after-nix-samba-installer-no-let.nix",
            )
            .unwrap(),
    )
    .debug_with(|b| Some(format!("{b:?}")))
}

/// Suite complète, y compris la lecture en échec des signets GTK de la migration.
#[test]
#[ignore = "BUG-TEST-12-002"]
fn every_check_runs() {
    let report = suite().run_all();
    report.assert_passed();
    assert!(report.skipped().is_empty(), "{report}");
    assert_eq!(report.outcomes.len(), Check::ALL.len());
}

/// Tous les contrôles sauf `ReadErrorDegraded` avec l'arbre de migration (BUG-TEST-12-002).
#[test]
fn every_check_runs_except_the_legacy_bookmarks_read_error() {
    let suite = suite();
    for check in Check::ALL {
        if check == Check::ReadErrorDegraded {
            continue;
        }
        suite.run(check);
    }
}

/// Les erreurs de lecture des fichiers du panneau donnent `Degraded` (sans migration).
#[test]
fn read_errors_degrade_without_the_legacy_tree() {
    let suite = glfos_panel_testkit::ContractSuite::new(
        glfos_panel_network_shares::descriptor(),
        glfos_panel_network_shares::backend,
    )
    .handler(glfos_panel_network_shares::privileged_handler())
    .edit(|b| {
        let _ = b
            .features_mut()
            .remote
            .add(RemoteShare::new("/media/x", "x", "//h/s"));
    });
    suite.run(Check::ReadErrorDegraded);
}
