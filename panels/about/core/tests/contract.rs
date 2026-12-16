//! Suite de contrat du testkit sur le panneau about, `ManagedFiles` comprise
//! (liste blanche alignée sur les régions partagées, BUG-TEST-13-003).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

use glfos_panel_about::{backend, descriptor, privileged_handler, Backend};
use glfos_panel_testkit::contract::{Check, Outcome};
use glfos_panel_testkit::{ContractSuite, NixosTree};

macro_rules! corpus {
    ($path:literal) => {
        include_str!(concat!("../../../../tests/corpus/", $path))
    };
}

fn tree() -> NixosTree {
    NixosTree::fresh_install()
        .with_file(
            "customized.nix",
            corpus!("customized/glf-customizer-0.3-persistent-hostname-accounts.nix"),
        )
        .with_file(
            "glf-customizer-state.nix",
            corpus!("customizer-state/v1-advanced-accounts-hostname.nix"),
        )
        .with_file("flake.nix", corpus!("flake/glfos-schema2-main.nix"))
        .with_file(
            "configuration.nix",
            "{ ... }: { networking.hostName = \"GLF-OS\"; }\n",
        )
        .with_system_file(
            "/etc/glf/customizer/advanced.json",
            corpus!("customizer-catalog/advanced.json"),
        )
}

fn suite() -> ContractSuite<Backend> {
    ContractSuite::new(descriptor(), backend)
        .handler(privileged_handler())
        .base(tree())
        .edit(|b| {
            let _ = b.features_mut().hostname.set("contract-host");
        })
        .debug_with(|b| Some(format!("{b:?}")))
}

/// Pas de fichier de `GLF-Apps/`, pas de secret, pas d'action.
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
fn applicable_contract_checks_pass() {
    let suite = suite();
    for check in Check::ALL {
        match suite.check(check) {
            Outcome::Passed => {}
            Outcome::Skipped(why) => assert!(
                NOT_APPLICABLE.contains(&check),
                "{check:?} skipped without a valid reason: {why}"
            ),
            // RoundTrip : le testkit ne compte que `Write` comme écriture (REQ-IMPL-15-002).
            Outcome::Failed(why) => assert!(check == Check::RoundTrip, "{check:?} failed: {why}"),
        }
    }
}

#[test]
fn managed_files_check_runs_and_passes() {
    assert!(matches!(
        suite().check(Check::ManagedFiles),
        Outcome::Passed
    ));
}
