//! Interprétation des fichiers lus : catalogue du mode avancé, `customized.nix`,
//! état durable, `flake.nix`, `configuration.nix` (§4.5).
//!
//! Prudent : un fichier lu mais incompris ne met pas les informations en
//! lecture seule hors d'atteinte, mais **verrouille** le nom de la machine
//! (rien n'est écrasé) et le dit dans `health()`.

use std::sync::Arc;

use glfos_customized::state::{self, State, StateError};
use glfos_customized::writer::{self, EditError};
use glfos_customized::AdvancedCatalog;
use glfos_nix::flake;
use glfos_panel_api::Issue;

use crate::files::Snapshot;
use crate::shared::{Facts, Reading};

/// Données lues, communes aux fonctionnalités.
#[derive(Debug, Clone)]
pub struct Inputs {
    /// Catalogue du mode avancé (`None` : le nom n'est pas modifiable).
    pub advanced: Option<Arc<AdvancedCatalog>>,
    /// État durable fusionné avec ce que `customized.nix` contient.
    pub state: State,
    /// Nom de la machine défini par `configuration.nix`, s'il y est.
    pub machine_name: Option<String>,
    /// Raison pour laquelle le nom ne peut pas être écrit (fichier incompris).
    pub locked: Option<String>,
    /// Canal du flake.
    pub channel: Reading,
    /// Bureau (état durable, shells présents, `configuration.nix`).
    pub desktop: Reading,
    /// Informations du système.
    pub facts: Facts,
}

/// Résultat de l'interprétation.
#[derive(Debug, Clone)]
pub struct Interpreted {
    /// Données pour les fonctionnalités.
    pub inputs: Inputs,
    /// Remarques (`health()`).
    pub issues: Vec<Issue>,
}

fn text(content: &Option<Vec<u8>>) -> Option<String> {
    content
        .as_deref()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
}

/// Interprète les fichiers lus.
pub fn interpret(snapshot: &Snapshot) -> Interpreted {
    let mut issues = Vec::new();
    let mut locked: Option<String> = None;

    let advanced = match text(&snapshot.advanced.content) {
        None => None,
        Some(content) => {
            match AdvancedCatalog::parse(&content) {
                Ok((advanced, _skipped)) => Some(Arc::new(advanced)),
                Err(detail) => {
                    issues.push(
                    Issue::warning("The computer name cannot be changed: the advanced catalog cannot be read")
                        .with_path(snapshot.advanced.real_path.clone())
                        .with_detail(detail),
                );
                    None
                }
            }
        }
    };

    let mut durable = match text(&snapshot.state.content) {
        None => State::default(),
        Some(content) => match state::parse_state(&content) {
            Ok(state) => state,
            Err(error) => {
                let message = match error {
                    StateError::UnsupportedFormat(_) => {
                        "glf-customizer-state.nix was written by a newer version; nothing will be changed"
                    }
                    _ => "glf-customizer-state.nix cannot be read",
                };
                issues.push(
                    Issue::error(message)
                        .with_path(snapshot.state.real_path.clone())
                        .with_detail(error.to_string()),
                );
                locked = Some(message.to_owned());
                State::default()
            }
        },
    };
    if let Some(content) = text(&snapshot.customized.content) {
        state::overlay(
            &mut durable,
            state::parse_customized(&content, advanced.as_deref()),
        );
        match writer::analyze(&content) {
            Ok(analysis) if analysis.foreign_config => {
                let message = "customized.nix defines `config` outside the managed region; the computer name cannot be written";
                issues.push(Issue::error(message).with_path(snapshot.customized.real_path.clone()));
                locked.get_or_insert_with(|| message.to_owned());
            }
            Ok(_) => {}
            Err(EditError::NotRecognized(detail)) => {
                let message =
                    "customized.nix is not understood; the computer name cannot be written";
                issues.push(
                    Issue::error(message)
                        .with_path(snapshot.customized.real_path.clone())
                        .with_detail(detail),
                );
                locked.get_or_insert_with(|| message.to_owned());
            }
            Err(_) => {}
        }
    }

    let configuration = text(&snapshot.configuration.content);
    let machine_name = configuration
        .as_deref()
        .and_then(|c| state::configuration_value(c, "networking.hostName"));

    let flake_text = text(&snapshot.flake.content);
    let channel = Reading::from_text(
        flake_text.as_deref().and_then(flake::channel),
        if flake_text.is_some() {
            "the flake does not point at a known channel"
        } else {
            "flake.nix is missing"
        },
    );
    let desktop = Reading::from_text(
        durable
            .desktop
            .clone()
            .or_else(|| state::detect_desktop(|shell| snapshot.shells.iter().any(|s| s == shell)))
            .or_else(|| {
                configuration
                    .as_deref()
                    .and_then(|c| state::configuration_value(c, "glf.environment.type"))
            }),
        "no desktop detected",
    );

    Interpreted {
        inputs: Inputs {
            advanced,
            state: durable,
            machine_name,
            locked,
            channel,
            desktop,
            facts: snapshot.facts.clone(),
        },
        issues,
    }
}
