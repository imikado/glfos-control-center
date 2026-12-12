//! `glfos-control-center-helper` : binaire privilégié lancé par `pkexec`,
//! sans GTK (spec §5.2).
//!
//! Squelette posé par IMPL-00 (vague 0) : interface en ligne de commande et
//! codes de sortie du protocole (`docs/protocol/`). La séquence de §5.1
//! (étapes 6 à 14) appartient à IMPL-03.
//!
//! ```text
//! glfos-control-center-helper apply [--dry-run]       plan + secrets sur stdin
//! glfos-control-center-helper immediate [--dry-run]   actions immédiates (§5.6)
//! glfos-control-center-helper --version
//! ```

use std::io::Write;
use std::process::ExitCode;

use glfos_core::entity::{HelperCommand, HelperExit, PROTOCOL_VERSION};
use glfos_panel_api::{Event, ResultStatus};

fn emit(event: &Event) {
    let mut out = std::io::stdout().lock();
    // Une interface fermée ne doit pas interrompre le helper (§5.8) : les
    // erreurs d'écriture sont ignorées.
    let _ = writeln!(out, "{}", event.to_json_line());
    let _ = out.flush();
}

fn exit(code: HelperExit) -> ExitCode {
    // Invariant : tous les codes de HelperExit tiennent sur un octet.
    ExitCode::from(u8::try_from(code.code()).unwrap_or(u8::MAX))
}

fn usage() -> ExitCode {
    eprintln!("usage: glfos-control-center-helper <apply|immediate> [--dry-run] | --version");
    exit(HelperExit::Usage)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, flags) = match args.split_first() {
        Some((first, rest)) => (first.as_str(), rest),
        None => return usage(),
    };
    let command = match command {
        "--version" => {
            println!(
                "glfos-control-center-helper {} (protocol {PROTOCOL_VERSION}, {} panels, {} handlers)",
                env!("CARGO_PKG_VERSION"),
                glfos_registry::descriptors().len(),
                glfos_registry::handlers().len(),
            );
            return exit(HelperExit::Success);
        }
        "apply" => HelperCommand::Apply,
        "immediate" => HelperCommand::Immediate,
        _ => return usage(),
    };
    if flags.iter().any(|f| f != "--dry-run") {
        return usage();
    }
    emit(&Event::Result {
        status: ResultStatus::Refused,
        reboot_required: false,
        reason: Some("not_implemented".into()),
        message: Some(format!(
            "helper command {:?} is not implemented yet",
            command.as_str()
        )),
    });
    exit(HelperExit::Internal)
}
