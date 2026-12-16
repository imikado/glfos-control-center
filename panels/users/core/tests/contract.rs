//! Suite de contrat du testkit sur le panneau users, `ManagedFiles` comprise
//! (liste blanche alignée sur les régions partagées, BUG-TEST-13-003).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

use glfos_panel_testkit::contract::{Check, Outcome};
use glfos_panel_testkit::{ContractSuite, NixosTree};
use glfos_panel_users::{backend, descriptor, privileged_handler, Backend};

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
        .with_system_file(
            "/etc/glf/customizer/advanced.json",
            corpus!("customizer-catalog/advanced.json"),
        )
        .with_system_file("/var/lib/nixos/declarative-users", "glfuser alice")
}

fn suite() -> ContractSuite<Backend> {
    ContractSuite::new(descriptor(), backend)
        .handler(privileged_handler())
        .base(tree())
        .edit(|b| {
            let _ = b
                .features_mut()
                .groups
                .set("glfuser", "networkmanager", true);
        })
        .secret(|b, password| {
            let _ = b.create_account("contract", "Contract", false, password);
        })
        .debug_with(|b| Some(format!("{b:?}")))
}

/// Pas de fichier de `GLF-Apps/` : rien à empreinter ni à migrer.
const NOT_APPLICABLE: &[Check] = &[
    Check::FingerprintIdentical,
    Check::FingerprintModifiedRecognized,
    Check::FingerprintModifiedUnrecognized,
    Check::FingerprintJsonMissing,
    Check::FingerprintNixMissing,
    Check::FingerprintFutureVersion,
    Check::MigrationsIdempotent,
    Check::LegacyFiles,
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
fn managed_files_and_secret_checks_actually_run() {
    let suite = suite();
    assert!(matches!(suite.check(Check::ManagedFiles), Outcome::Passed));
    assert!(matches!(suite.check(Check::NoSecretLeak), Outcome::Passed));
}
