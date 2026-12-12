//! `glfos-control-center` : application GTK, racine de composition (spec §3, §4.2).
//!
//! Squelette posé par IMPL-00 (vague 0). La fenêtre, le chargement des
//! panneaux, la barre d'attente et le pipeline d'application appartiennent à
//! IMPL-04.

use std::process::ExitCode;

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!(
            "glfos-control-center {} ({} panels)",
            env!("CARGO_PKG_VERSION"),
            glfos_registry::descriptors().len()
        );
        return ExitCode::SUCCESS;
    }
    eprintln!("glfos-control-center: the main window is not implemented yet");
    ExitCode::FAILURE
}
