//! La suite de contrat, avec toutes ses fixtures, sur le panneau `demo`
//! (modèle du contrat) : aucune vérification ne doit échouer ni être sautée.

mod common;

use glfos_panel_testkit::contract::{Check, Outcome};

glfos_panel_testkit::contract_suite!(glfos_panel_demo, |suite| suite
    .edit(|b| {
        b.set_enabled(true);
        b.set_message(crate::common::MESSAGE);
        b.set_marker(Some("Marker from the contract suite".into()));
    })
    .secret(|b, pin| b.set_pin(Some(pin)))
    .legacy("demo v0", crate::common::demo_legacy_tree()));

#[test]
fn every_check_runs_on_demo() {
    let suite = glfos_panel_testkit::ContractSuite::new(
        glfos_panel_demo::descriptor(),
        glfos_panel_demo::backend,
    )
    .handler(glfos_panel_demo::privileged_handler())
    .edit(|b| {
        b.set_enabled(true);
        b.set_message(common::MESSAGE);
        b.set_marker(Some("Marker from the contract suite".into()));
    })
    .secret(|b, pin| b.set_pin(Some(pin)))
    .legacy("demo v0", common::demo_legacy_tree())
    .debug_with(|b| Some(format!("{b:?}")));
    let report = suite.run_all();
    report.assert_passed();
    assert!(report.skipped().is_empty(), "{report}");
    assert_eq!(report.outcomes.len(), Check::ALL.len());
    assert!(report.outcomes.iter().all(|(_, o)| *o == Outcome::Passed));
}
