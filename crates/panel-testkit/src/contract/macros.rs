//! La macro [`contract_suite!`](crate::contract_suite).

/// Génère un test par vérification de la suite de contrat pour la crate
/// `core` d'un panneau (dans un module `panel_contract`).
///
/// À placer dans `panels/<id>/core/tests/contract.rs` (le squelette de
/// `cargo xtask new-panel` le fait) :
///
/// ```ignore
/// // Sans fixture : tout ce qui ne demande pas de connaître le panneau.
/// glfos_panel_testkit::contract_suite!(glfos_panel_firewall);
/// ```
///
/// Avec fixtures (cas d'usage du panneau, ancien fichier, secret) :
///
/// ```ignore
/// glfos_panel_testkit::contract_suite!(glfos_panel_demo, |suite| suite
///     .edit(|b| {
///         b.set_enabled(true);
///         b.set_message("Hello");
///     })
///     .secret(|b, pin| b.set_pin(Some(pin)))
///     .legacy("demo v0", glfos_panel_testkit::NixosTree::fresh_install()
///         .with_file("customConfig/demo.nix", "{ ... }:\n{\n}\n")));
/// ```
///
/// La crate doit exposer les fonctions du registre (`descriptor`,
/// `backend`, `privileged_handler`, `type Backend`, voir `glfos-panel-api`).
/// Si `Backend` implémente `Debug`, la suite vérifie aussi qu'aucun secret
/// n'y apparaît.
#[macro_export]
macro_rules! contract_suite {
    ($core:ident) => {
        $crate::contract_suite!($core, |suite| suite);
    };
    ($core:ident, $configure:expr) => {
        #[allow(unused_imports)]
        mod panel_contract {
            use super::*;
            use $crate::contract::probe::{ViaDebug as _, ViaNothing as _};
            use $crate::contract::Check;

            fn suite() -> $crate::contract::ContractSuite<$core::Backend> {
                let suite =
                    $crate::contract::ContractSuite::new($core::descriptor(), $core::backend)
                        .handler($core::privileged_handler())
                        .debug_with(|backend: &$core::Backend| {
                            (&$crate::contract::probe::DebugProbe(backend)).debug_string()
                        });
                $crate::contract::configure(suite, $configure)
            }

            #[test]
            fn descriptor() {
                suite().run(Check::Descriptor);
            }
            #[test]
            fn round_trip() {
                suite().run(Check::RoundTrip);
            }
            #[test]
            fn fingerprint_identical() {
                suite().run(Check::FingerprintIdentical);
            }
            #[test]
            fn fingerprint_modified_recognized() {
                suite().run(Check::FingerprintModifiedRecognized);
            }
            #[test]
            fn fingerprint_modified_unrecognized() {
                suite().run(Check::FingerprintModifiedUnrecognized);
            }
            #[test]
            fn fingerprint_json_missing() {
                suite().run(Check::FingerprintJsonMissing);
            }
            #[test]
            fn fingerprint_nix_missing() {
                suite().run(Check::FingerprintNixMissing);
            }
            #[test]
            fn fingerprint_future_version() {
                suite().run(Check::FingerprintFutureVersion);
            }
            #[test]
            fn managed_files() {
                suite().run(Check::ManagedFiles);
            }
            #[test]
            fn expected_state() {
                suite().run(Check::ExpectedState);
            }
            #[test]
            fn discard() {
                suite().run(Check::Discard);
            }
            #[test]
            fn read_error_degraded() {
                suite().run(Check::ReadErrorDegraded);
            }
            #[test]
            fn migrations_idempotent() {
                suite().run(Check::MigrationsIdempotent);
            }
            #[test]
            fn legacy_files() {
                suite().run(Check::LegacyFiles);
            }
            #[test]
            fn deterministic() {
                suite().run(Check::Deterministic);
            }
            #[test]
            fn no_secret_leak() {
                suite().run(Check::NoSecretLeak);
            }
            #[test]
            fn actions() {
                suite().run(Check::Actions);
            }
        }
    };
}
