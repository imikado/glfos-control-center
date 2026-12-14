//! Interprétation des fichiers lus : catalogue du mode avancé,
//! `customized.nix`, état durable (§4.5).
//!
//! Prudent : un fichier lu mais incompris met le panneau en `Degraded` (rien
//! n'est écrasé), jamais un état par défaut silencieux. Seule l'absence de
//! l'entrée `accounts` du catalogue masque le panneau.

use std::sync::Arc;

use glfos_customized::state::{self, State, StateError};
use glfos_customized::writer::{self, EditError};
use glfos_customized::AdvancedCatalog;
use glfos_panel_api::Issue;

use crate::files::Snapshot;
use crate::shared::SystemView;

/// Données lues, communes aux fonctionnalités.
#[derive(Debug, Clone)]
pub struct Inputs {
    /// Catalogue du mode avancé (avec l'entrée `accounts`).
    pub advanced: Arc<AdvancedCatalog>,
    /// État durable fusionné avec ce que `customized.nix` contient.
    pub state: State,
    /// Comptes et groupes du système.
    pub system: SystemView,
}

/// Résultat de l'interprétation.
#[derive(Debug, Clone)]
pub struct Interpreted {
    /// Données pour les fonctionnalités.
    pub inputs: Inputs,
    /// Remarques sans gravité (`health()`).
    pub issues: Vec<Issue>,
}

/// Panneau utilisable ou non.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// Chargé.
    Ready(Box<Interpreted>),
    /// Le catalogue ne publie pas l'entrée `accounts` : panneau non proposé.
    Hidden(String),
    /// Lecture ou interprétation en échec : lecture seule.
    Degraded(Vec<Issue>),
}

fn text(content: &Option<Vec<u8>>) -> Option<String> {
    content
        .as_deref()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
}

fn degraded(message: &str, path: &std::path::Path, detail: String) -> Outcome {
    Outcome::Degraded(vec![Issue::error(message)
        .with_path(path)
        .with_detail(detail)])
}

/// Interprète les fichiers lus.
pub fn interpret(snapshot: &Snapshot) -> Outcome {
    let Some(content) = text(&snapshot.advanced.content) else {
        return Outcome::Hidden("The GLF OS catalog does not publish user accounts".to_owned());
    };
    let advanced = match AdvancedCatalog::parse(&content) {
        Ok((advanced, _skipped)) => Arc::new(advanced),
        Err(_) => {
            return Outcome::Hidden("The GLF OS advanced catalog cannot be read".to_owned());
        }
    };
    if advanced.accounts_entry().is_none() {
        return Outcome::Hidden("The GLF OS catalog does not publish user accounts".to_owned());
    }
    let mut issues = Vec::new();

    // État durable : un format inconnu (retour arrière) n'est jamais réécrit.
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
                return degraded(message, &snapshot.state.real_path, error.to_string());
            }
        },
    };
    if let Some(content) = text(&snapshot.customized.content) {
        state::overlay(
            &mut durable,
            state::parse_customized(&content, Some(&advanced)),
        );
        match writer::analyze(&content) {
            Ok(analysis) if analysis.foreign_config => issues.push(
                Issue::error("customized.nix defines `config` outside the managed region; the accounts cannot be written")
                    .with_path(snapshot.customized.real_path.clone()),
            ),
            Ok(_) => {}
            Err(EditError::NotRecognized(detail)) => issues.push(
                Issue::error("customized.nix is not understood; the accounts cannot be written")
                    .with_path(snapshot.customized.real_path.clone())
                    .with_detail(detail),
            ),
            Err(_) => {}
        }
    }

    Outcome::Ready(Box::new(Interpreted {
        inputs: Inputs {
            advanced,
            state: durable,
            system: snapshot.system.clone(),
        },
        issues,
    }))
}
