//! Helper privilégié du GLF OS Control Center, lancé par `pkexec`, **sans
//! GTK** (spec §5.2). Bibliothèque : la séquence d'application (§5.1, étapes
//! 6 à 14), testable sans être root ; `main.rs` n'est que la racine de
//! composition.
//!
//! | Module | Rôle |
//! |---|---|
//! | [`run`] | ligne de commande, verrou, séquence `apply` / `immediate` / `recover`, `last-apply.json` |
//! | [`revalidate`] | étape 7 : liste blanche, handlers, empreintes, contenu final, `--parse` |
//! | [`rebuild`] | étapes 8, 9, 11 à 13 : pré-évaluation, attente de glf-update, dossier préparé, glf-update / nixos-rebuild |
//! | [`transaction`] | étape 10 : sauvegardes, journal, écritures, restauration, rotation |
//! | [`root`] | `RootSystem` des actions des panneaux |
//! | [`outcome`] | codes de sortie, événement `result`, relais vers journald |
//! | [`host`] | verrous, droits, processus, journald |
//! | [`strict_fs`], [`interim`] | adaptateurs provisoires (voir [`interim`]) |
//!
//! Sécurité (§8.1) : entrée limitée en taille et revalidée en entier, aucun
//! lien suivi, écritures atomiques, aucun shell, programmes par chemin
//! absolu, aucun secret dans les journaux. `SIGPIPE` est ignoré par le
//! runtime Rust avant `main` : une interface fermée n'interrompt pas une
//! reconstruction (les écritures sur la sortie fermée sont ignorées).

#[cfg(all(feature = "testing", not(debug_assertions)))]
compile_error!(
    "the `testing` feature accepts GLFOS_CC_* overrides and must never be built in release mode (§8.3)"
);

pub mod context;
pub mod host;
pub mod interim;
pub mod nix_editor;
pub mod outcome;
pub mod rebuild;
pub mod revalidate;
pub mod root;
pub mod run;
pub mod strict_fs;
pub mod transaction;

use std::ffi::OsString;
use std::io::Write;
use std::sync::Arc;

use glfos_core::contract::Ports;
use glfos_core::SystemPaths;
use glfos_panel_api::{Event, EventSink};

pub use context::{Context, PreEvaluation, Settings};
pub use run::{execute, parse_args, Cli, Command, Parsed, RecoverMode};

/// Vrai dans un binaire de test (surcharges `GLFOS_CC_*` acceptées).
pub const TESTING: bool = cfg!(feature = "testing");

/// Variable lue **seulement** avec la feature `testing` : `skip` saute la
/// pré-évaluation (un vrai flake ne s'évalue pas en bac à sable).
pub const ENV_PREEVAL: &str = "GLFOS_CC_PREEVAL";
/// Variable lue **seulement** avec la feature `testing` : faux `nixos-rebuild`.
pub const ENV_NIXOS_REBUILD: &str = "GLFOS_CC_NIXOS_REBUILD";

/// Sortie des événements : JSON Lines sur la sortie standard. Les erreurs
/// d'écriture (interface fermée) sont ignorées (§5.8).
#[derive(Debug, Default)]
pub struct StdoutSink;

impl EventSink for StdoutSink {
    fn emit(&mut self, event: Event) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{}", event.to_json_line());
        let _ = out.flush();
    }
}

/// Racine de composition : contexte du vrai système, ou du bac à sable
/// `GLFOS_CC_ROOT` dans un binaire de test.
///
/// `env` lit une variable d'environnement ; elle n'est consultée qu'avec la
/// feature `testing` (§8.3).
pub fn compose(env: impl Fn(&str) -> Option<OsString>) -> Context {
    let paths = if TESTING {
        SystemPaths::from_env(&env)
    } else {
        SystemPaths::system()
    };
    let host = host::SysHost {
        journal_socket: paths.resolve(std::path::Path::new("/run/systemd/journal/socket")),
    };
    let mut ports = Ports::unimplemented(paths.clone());
    ports.fs = Arc::new(strict_fs::StrictFs);
    ports.nix = Arc::new(interim::CliNix::new(host.clone()));
    ports.updates = Arc::new(interim::ProcLocksMonitor {
        lock: paths.glf_update_lock.clone(),
        proc_locks: paths.proc_locks.clone(),
    });
    let mut settings = Settings::default();
    if TESTING {
        if env(ENV_PREEVAL).is_some_and(|v| v == "skip") {
            settings.pre_evaluation = PreEvaluation::Skip;
        }
        if let Some(p) = env(ENV_NIXOS_REBUILD).filter(|v| !v.is_empty()) {
            settings.nixos_rebuild = p.into();
        }
    }
    Context {
        ports,
        editor: Box::new(nix_editor::GlfosNixEditor),
        host: Box::new(host),
        descriptors: glfos_registry::descriptors(),
        handlers: glfos_registry::handlers(),
        settings,
    }
}

#[cfg(test)]
mod tests;
