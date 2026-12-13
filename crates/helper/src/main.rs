//! `glfos-control-center-helper` : binaire privilégié lancé par `pkexec`,
//! sans GTK (spec §5.2). Racine de composition seulement : la séquence est
//! dans la bibliothèque `glfos_helper`.
//!
//! ```text
//! glfos-control-center-helper apply [--dry-run]                       plan + secrets sur stdin
//! glfos-control-center-helper immediate [--dry-run]                   actions immédiates (§5.6)
//! glfos-control-center-helper recover <restore|finish> [--dry-run]    reprise (§5.8)
//! glfos-control-center-helper --version
//! ```

use std::io::Read;
use std::process::ExitCode;

use glfos_core::entity::{HelperExit, PROTOCOL_VERSION};
use glfos_helper::{compose, execute, parse_args, Command, Parsed, StdoutSink, TESTING};

fn exit(code: HelperExit) -> ExitCode {
    // Invariant : tous les codes de HelperExit tiennent sur un octet.
    ExitCode::from(u8::try_from(code.code()).unwrap_or(u8::MAX))
}

fn main() -> ExitCode {
    // SIGPIPE est déjà ignoré par le runtime Rust : une interface fermée ne
    // tue pas le helper pendant une reconstruction (§5.8).
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse_args(&args) {
        Some(Parsed::Run(cli)) => cli,
        Some(Parsed::Version) => {
            println!(
                "glfos-control-center-helper {} (protocol {PROTOCOL_VERSION}, {} panels, {} handlers{})",
                env!("CARGO_PKG_VERSION"),
                glfos_registry::descriptors().len(),
                glfos_registry::handlers().len(),
                if TESTING { ", TESTING BUILD" } else { "" },
            );
            return exit(HelperExit::Success);
        }
        None => {
            eprintln!(
                "usage: glfos-control-center-helper <apply|immediate|recover restore|recover finish> [--dry-run] | --version"
            );
            return exit(HelperExit::Usage);
        }
    };
    let ctx = compose(|name| std::env::var_os(name));
    let mut input = Vec::new();
    if matches!(cli.command, Command::Request(_)) {
        // Lecture bornée : un dépassement est refusé avant tout traitement (§5.8).
        let limit = glfos_helper::run::max_input_bytes(&ctx) as u64 + 1;
        if std::io::stdin()
            .lock()
            .take(limit)
            .read_to_end(&mut input)
            .is_err()
        {
            input.clear();
        }
    }
    exit(execute(&ctx, cli, &input, &mut StdoutSink))
}
