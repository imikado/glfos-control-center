//! `cargo xtask` : voir la documentation de la bibliothèque `xtask`.

use std::process::ExitCode;

fn main() -> ExitCode {
    xtask::main_with(&xtask::descriptors::from_cargo)
}
