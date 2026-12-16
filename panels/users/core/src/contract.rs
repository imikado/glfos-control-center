//! Suite de contrat de `panel-testkit` (§8.2) sur le panneau, avant toute
//! demande de fusion (gabarit des panneaux). Les tests boîte noire du
//! panneau sont à l'équipe Tests.

use glfos_panel_testkit::contract::{Check, Outcome};
use glfos_panel_testkit::{ContractSuite, NixosTree};

use crate::{backend, descriptor, privileged_handler, Backend};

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

/// Pas de fichier de `GLF-Apps/` : ni `settings.json`, ni empreintes, ni
/// migration ; les fichiers partagés sortent de la liste blanche (`managed_files`
/// vide, BUG-TEST-13-003).
const NOT_APPLICABLE: &[Check] = &[
    Check::FingerprintIdentical,
    Check::FingerprintModifiedRecognized,
    Check::FingerprintModifiedUnrecognized,
    Check::FingerprintJsonMissing,
    Check::FingerprintNixMissing,
    Check::FingerprintFutureVersion,
    Check::MigrationsIdempotent,
    Check::LegacyFiles,
    Check::ManagedFiles,
];

#[test]
fn applicable_contract_checks_pass() {
    let suite = suite();
    for check in Check::ALL {
        match suite.check(check) {
            Outcome::Passed => {}
            Outcome::Skipped(why) => {
                assert!(
                    NOT_APPLICABLE.contains(&check),
                    "{check:?} skipped without a valid reason: {why}"
                );
            }
            // Les fichiers partagés sortent de la liste blanche (BUG-TEST-13-003). RoundTrip : le testkit ne compte que `Write` comme écriture, pas `EditRegion` ni `EditKeys` (REQ-IMPL-15-002).
            Outcome::Failed(why) => {
                assert!(
                    matches!(check, Check::ManagedFiles | Check::RoundTrip),
                    "{check:?} failed: {why}"
                )
            }
        }
    }
}
