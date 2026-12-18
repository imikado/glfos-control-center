//! Interprétation des fichiers lus : catalogues, `customized.nix`, état
//! durable, `flake.nix`, `configuration.nix` (§4.5).
//!
//! Prudent : un fichier lu mais incompris met le panneau en `Degraded` (rien
//! n'est écrasé), jamais un état par défaut silencieux. Seule l'absence du
//! catalogue (système sans le module GLF OS) masque le panneau.

use std::sync::Arc;

use glfos_customized::state::{self, State, StateError};
use glfos_customized::writer::{self, EditError};
use glfos_customized::{AdvancedCatalog, Catalog};
use glfos_nix::flake;
use glfos_panel_api::{Issue, Severity};

use crate::files::Snapshot;

/// Données lues, communes aux fonctionnalités.
#[derive(Debug, Clone)]
pub struct Inputs {
    /// Catalogue des profils, bureaux, groupes et applications.
    pub catalog: Arc<Catalog>,
    /// Catalogue du mode avancé (`None` : le mode est masqué).
    pub advanced: Option<Arc<AdvancedCatalog>>,
    /// État durable fusionné avec ce que `customized.nix` contient.
    pub state: State,
    /// Profil de départ : forcé par l'état, sinon l'édition choisie à
    /// l'installation, sinon le défaut du catalogue.
    pub profile: String,
    /// Bureau de départ : forcé par l'état, sinon le bureau en place.
    pub desktop: String,
    /// Canal du flake (`main`, `testing`), s'il est reconnu.
    pub channel: Option<String>,
    /// Le flake a un schéma connu : le canal peut être changé.
    pub channel_supported: bool,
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
    /// Catalogue absent : le panneau n'est pas proposé.
    Hidden(String),
    /// Lecture ou interprétation en échec : lecture seule.
    Degraded(Vec<Issue>),
}

fn degraded(message: &str, path: &std::path::Path, detail: String) -> Outcome {
    Outcome::Degraded(vec![Issue::error(message)
        .with_path(path)
        .with_detail(detail)])
}

fn text(content: &Option<Vec<u8>>) -> Option<String> {
    content
        .as_deref()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
}

fn default_profile(catalog: &Catalog) -> String {
    if catalog.profiles.contains_key("standard") {
        "standard".to_owned()
    } else {
        catalog.profiles.keys().next().cloned().unwrap_or_default()
    }
}

fn default_desktop(catalog: &Catalog) -> String {
    if catalog.desktops.contains_key("gnome") {
        "gnome".to_owned()
    } else {
        catalog
            .desktops
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| "gnome".to_owned())
    }
}

/// Interprète les fichiers lus.
pub fn interpret(snapshot: &Snapshot) -> Outcome {
    let Some(catalog_bytes) = &snapshot.catalog.content else {
        return Outcome::Hidden("The GLF OS catalog is not installed on this system".to_owned());
    };
    let catalog = match Catalog::parse(&String::from_utf8_lossy(catalog_bytes)) {
        Ok(catalog) => Arc::new(catalog),
        Err(detail) => {
            return degraded(
                "The GLF OS catalog cannot be read",
                &snapshot.catalog.real_path,
                detail,
            )
        }
    };
    let mut issues = Vec::new();

    // Mode avancé : tout défaut du catalogue masque le mode, sans bloquer.
    let advanced = match text(&snapshot.advanced.content) {
        None => None,
        Some(content) => match AdvancedCatalog::parse(&content) {
            Ok((advanced, _skipped)) => Some(Arc::new(advanced)),
            Err(detail) => {
                issues.push(
                    Issue::warning("Advanced mode is hidden: its catalog cannot be read")
                        .with_path(snapshot.advanced.real_path.clone())
                        .with_detail(detail),
                );
                None
            }
        },
    };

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
                    StateError::MissingFormat | StateError::InvalidFormat => {
                        "glf-customizer-state.nix has no readable format line"
                    }
                    StateError::InvalidBoolean { .. } => {
                        "glf-customizer-state.nix contains a line the Control Center does not understand"
                    }
                };
                return degraded(message, &snapshot.state.real_path, error.to_string());
            }
        },
    };
    let customized = text(&snapshot.customized.content);
    if let Some(content) = &customized {
        state::overlay(
            &mut durable,
            state::parse_customized(content, advanced.as_deref()),
        );
        match writer::analyze(content) {
            Ok(analysis) => {
                if analysis.foreign_config {
                    issues.push(
                        Issue::error("customized.nix defines `config` outside the managed region; the changes cannot be written")
                            .with_path(snapshot.customized.real_path.clone()),
                    );
                } else if !analysis.foreign_attrs.is_empty() {
                    issues.push(
                        Issue::new(
                            Severity::Info,
                            "customized.nix has settings of its own: the managed region is written in flat form, without protection for older GLF OS versions. Free-form settings belong in customConfig/default.nix",
                        )
                        .with_path(snapshot.customized.real_path.clone())
                        .with_detail(analysis.foreign_attrs.join(", ")),
                    );
                }
            }
            Err(EditError::NotRecognized(detail)) => issues.push(
                Issue::error("customized.nix is not understood; the changes cannot be written")
                    .with_path(snapshot.customized.real_path.clone())
                    .with_detail(detail),
            ),
            Err(_) => {}
        }
    }

    let configuration = text(&snapshot.configuration.content);
    let edition = configuration
        .as_deref()
        .and_then(|c| state::configuration_value(c, "glf.environment.edition"));
    let profile = durable
        .profile
        .clone()
        .or(edition)
        .filter(|p| catalog.profiles.contains_key(p))
        .unwrap_or_else(|| default_profile(&catalog));
    let desktop = durable
        .desktop
        .clone()
        .or_else(|| state::detect_desktop(|shell| snapshot.shells.iter().any(|s| s == shell)))
        .or_else(|| {
            configuration
                .as_deref()
                .and_then(|c| state::configuration_value(c, "glf.environment.type"))
        })
        .filter(|d| catalog.desktops.is_empty() || catalog.desktops.contains_key(d))
        .unwrap_or_else(|| default_desktop(&catalog));

    let flake_text = text(&snapshot.flake.content);
    let channel = flake_text.as_deref().and_then(flake::channel);
    let channel_supported = flake_text.as_deref().is_some_and(flake::is_supported);
    if flake_text.is_some() && !channel_supported {
        issues.push(
            Issue::warning("flake.nix has an unknown schema: the channel cannot be changed; update GLF OS first")
                .with_path(snapshot.flake.real_path.clone()),
        );
    }

    Outcome::Ready(Box::new(Interpreted {
        inputs: Inputs {
            catalog,
            advanced,
            state: durable,
            profile,
            desktop,
            channel,
            channel_supported,
        },
        issues,
    }))
}
