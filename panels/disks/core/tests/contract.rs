//! Suite de contrat de `panel-testkit` (§8.2) exécutée sur le panneau Disques.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;
use std::sync::Arc;

use common::*;
use glfos_panel_disks::format::infrastructure::DemoFormatter;
use glfos_panel_disks::inventory::infrastructure::StaticSource;
use glfos_panel_disks::DisksBackend;
use glfos_panel_testkit::contract::{Check, Outcome};

#[test]
fn every_check_runs() {
    let lsblk = fixture("lsblk-format-sandbox.json");
    // Un montage `/srv/home` plutôt que `/home` : la partition du LUKS monté existe dans l'inventaire.
    let hardware = corpus_text("hardware-configuration/separate-nix-boot-efi-home-swap.nix");
    let suite = glfos_panel_testkit::ContractSuite::new(
        glfos_panel_disks::descriptor(),
        move |ports: &glfos_core::contract::Ports| {
            DisksBackend::with_parts(
                ports.clone(),
                Arc::new(StaticSource(lsblk.clone())),
                Arc::new(DemoFormatter::default()),
            )
        },
    )
    .handler(glfos_panel_disks::privileged_handler())
    .edit(|b| {
        let _ = b.add_mount("/dev/sde1", "/media/contract");
    })
    .legacy(
        "nix-disk v0",
        glfos_panel_testkit::NixosTree::fresh_install().with_file(LEGACY, hardware.as_str()),
    )
    .debug_with(|b| Some(format!("{b:?}")));
    let report = suite.run_all();
    report.assert_passed();
    assert_eq!(report.outcomes.len(), Check::ALL.len());
    // Pas de secret dans ce panneau ; l'action de formatage est immédiate, pas rejouée par le contrat.
    assert!(
        report.outcomes.iter().all(|(c, o)| *o == Outcome::Passed
            || matches!(format!("{c:?}").as_str(), "NoSecretLeak" | "Actions")),
        "{report}"
    );
}
