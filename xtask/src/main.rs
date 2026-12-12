//! `cargo xtask` : outillage du projet (spec §4.7, §4.8, §9).
//!
//! Squelette posé par IMPL-00 (vague 0) ; les commandes appartiennent à IMPL-05.

use std::process::ExitCode;

const COMMANDS: &[&str] = &[
    "new-panel",
    "new-feature",
    "check-architecture",
    "desktop",
    "i18n",
];

fn main() -> ExitCode {
    match std::env::args().nth(1) {
        Some(command) if COMMANDS.contains(&command.as_str()) => {
            eprintln!("cargo xtask {command}: not implemented yet");
            ExitCode::FAILURE
        }
        _ => {
            eprintln!("usage: cargo xtask <{}>", COMMANDS.join("|"));
            ExitCode::from(64)
        }
    }
}
