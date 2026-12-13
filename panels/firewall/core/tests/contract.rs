//! Suite de contrat complète du panneau (fixtures d'IMPL-10, reprises telles quelles).
//! Demande `[dev-dependencies] glfos-panel-testkit` : REQ-TEST-10-001.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use glfos_panel_firewall::shared::{PortSpec, Protocol, Rule};
use glfos_panel_testkit::contract::{Check, Outcome};

#[test]
fn every_check_runs() {
    let suite = glfos_panel_testkit::ContractSuite::new(
        glfos_panel_firewall::descriptor(),
        glfos_panel_firewall::backend,
    )
    .handler(glfos_panel_firewall::privileged_handler())
    .edit(|b| {
        let _ = b.features_mut().rules.add(Rule::new("Contract", Protocol::Tcp, PortSpec::Single(4242)));
    })
    .legacy(
        "firewall v0",
        glfos_panel_testkit::NixosTree::fresh_install().with_file(
            "customConfig/firewall.nix",
            "# nfm:rule:SSH:tcp:22\n{ lib, config, pkgs, ... }:\n{\n  networking.firewall = {\n    enable = true;\n    allowedTCPPorts = [ 22 ];\n    allowedUDPPorts = [  ];\n    allowedTCPPortRanges = [];\n    allowedUDPPortRanges = [];\n    trustedInterfaces = [];\n  };\n}\n",
        ),
    )
    .debug_with(|b| Some(format!("{b:?}")));
    let report = suite.run_all();
    report.assert_passed();
    // Pas de secret dans ce panneau : NoSecretLeak est le seul contrôle sauté.
    assert!(
        report
            .skipped()
            .iter()
            .all(|c| format!("{c:?}") == "NoSecretLeak"),
        "{report}"
    );
    assert_eq!(report.outcomes.len(), Check::ALL.len());
    assert!(
        report
            .outcomes
            .iter()
            .all(|(c, o)| *o == Outcome::Passed || format!("{c:?}") == "NoSecretLeak"),
        "{report}"
    );
}
