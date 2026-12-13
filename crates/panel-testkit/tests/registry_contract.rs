//! La suite de contrat sur **chaque panneau du registre**, sans rien écrire
//! de propre au panneau (spec §8.2) : un panneau inscrit dans
//! `crates/registry/src/panels.rs` est vérifié dès sa première compilation.
//!
//! Sans fixture, les vérifications qui demandent des données (état à écrire,
//! ancien fichier, secret) sont sautées et listées sur la sortie d'erreur ;
//! elles sont faites par `panels/<id>/core/tests/contract.rs`
//! (`contract_suite!` avec fixtures).

use glfos_panel_testkit::contract::{BoxedBackend, ContractSuite};

#[test]
fn every_registered_panel_passes_the_contract_suite() {
    let descriptors = glfos_registry::descriptors();
    assert!(!descriptors.is_empty(), "no panel registered");
    let mut failures = Vec::new();
    for (index, descriptor) in descriptors.into_iter().enumerate() {
        let suite = ContractSuite::new(descriptor, move |ports| {
            BoxedBackend(
                glfos_registry::backends(ports)
                    .into_iter()
                    .nth(index)
                    .expect("backends() and descriptors() have the same order"),
            )
        })
        .handler(
            glfos_registry::handlers()
                .into_iter()
                .find(|h| h.panel_id() == descriptor.id),
        );
        let report = suite.run_all();
        eprintln!("{report}");
        if !report.failures().is_empty() {
            failures.push(report.to_string());
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Le registre et ses backends sont dans le même ordre (l'assemblage
/// ci-dessus en dépend).
#[test]
fn registry_order_is_stable() {
    let t = glfos_panel_testkit::TestPorts::new();
    let ids: Vec<_> = glfos_registry::backends(&t.ports())
        .iter()
        .map(|b| b.descriptor().id)
        .collect();
    let expected: Vec<_> = glfos_registry::descriptors().iter().map(|d| d.id).collect();
    assert_eq!(ids, expected);
}
