//! Suite de contrat de `panel-testkit` (§8.2) exécutée sur le panneau Personnalisation.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;

use common::*;
use glfos_panel_customization::{backend, descriptor, privileged_handler, Backend};
use glfos_panel_testkit::contract::{Check, Outcome};
use glfos_panel_testkit::ContractSuite;

fn suite() -> ContractSuite<Backend> {
    ContractSuite::new(descriptor(), |ports: &glfos_core::contract::Ports| {
        backend(ports)
    })
    .handler(privileged_handler())
    .base(tree())
    .edit(|b| {
        b.features_mut()
            .modules
            .set_app("internet", "firefox", false);
        b.features_mut()
            .advanced
            .set_value("update-level", "balanced");
    })
    .debug_with(|b| Some(format!("{b:?}")))
}

/// Contrôles qui ne s'appliquent pas : aucun fichier géré dans `GLF-Apps/`
/// (donc ni `settings.json` ni empreintes), pas de migration, pas de secret,
/// pas d'action root.
const NOT_APPLICABLE: &[Check] = &[
    Check::FingerprintIdentical,
    Check::FingerprintModifiedRecognized,
    Check::FingerprintModifiedUnrecognized,
    Check::FingerprintJsonMissing,
    Check::FingerprintNixMissing,
    Check::FingerprintFutureVersion,
    Check::MigrationsIdempotent,
    Check::LegacyFiles,
    Check::NoSecretLeak,
    Check::Actions,
];

#[test]
fn applicable_checks_pass() {
    let suite = suite();
    for check in Check::ALL {
        if check == Check::ManagedFiles {
            continue; // voir `managed_files_check_accepts_the_shared_files`
        }
        match suite.check(check) {
            Outcome::Passed => {}
            Outcome::Skipped(why) => {
                assert!(
                    NOT_APPLICABLE.contains(&check),
                    "{check:?} sauté sans raison valable : {why}"
                );
            }
            Outcome::Failed(why) => panic!("{check:?} : {why}"),
        }
    }
}

/// Le panneau écrit `customized.nix`, l'état durable et `flake.nix` : fichiers
/// partagés hors de `managed_files`, que la liste blanche du contrat refuse.
/// BUG-TEST-13-003 (tranché par INTEG-00 : à corriger dans le testkit par TEST-01, liste blanche de
/// `usecase::whitelist` ; `managed_files` reste vide). Le contrat doit
/// admettre les régions partagées.
#[test]
#[ignore = "BUG-TEST-13-003"]
fn managed_files_check_accepts_the_shared_files() {
    suite().run(Check::ManagedFiles);
}

#[test]
fn the_descriptor_declares_no_glf_apps_file() {
    assert!(descriptor().managed_files.is_empty());
    assert!(descriptor().legacy_files.is_empty());
    assert!(privileged_handler().is_none());
}
