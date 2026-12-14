//! Fonctionnalité `system-info` du panneau `about` (§4.8) : version de GLF OS,
//! canal, génération NixOS courante et bureau, en lecture seule.
//!
//! - `domain/` : analyse de `os-release` et des liens de génération, **sans E/S** ;
//! - `infrastructure/` : lecture à travers le port `FileSystem`.

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, Issue, ValidationError};

use crate::shared::{Inputs, Reading};

/// Nom de la fonctionnalité.
pub const NAME: &str = "system-info";

/// Informations affichées.
#[derive(Debug, Clone, Default)]
pub struct SystemInfo {
    loaded: Option<Info>,
}

/// Les informations en lecture seule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// Nom complet du système (« GLF-OS (Rising) 26.11 »).
    pub system: Reading,
    /// Version (`26.11`).
    pub version: Reading,
    /// Identifiant de construction.
    pub build: Reading,
    /// Canal (`main`, `testing`).
    pub channel: Reading,
    /// Génération NixOS courante.
    pub generation: Reading,
    /// Bureau.
    pub desktop: Reading,
}

impl Info {
    fn all(&self) -> [(&'static str, &Reading); 6] {
        [
            ("The system name cannot be read", &self.system),
            ("The GLF OS version cannot be read", &self.version),
            ("The build identifier cannot be read", &self.build),
            ("The channel cannot be read", &self.channel),
            ("The current generation cannot be read", &self.generation),
            ("The desktop cannot be read", &self.desktop),
        ]
    }
}

impl SystemInfo {
    /// Informations lues (`None` : panneau non chargé ou illisible).
    pub fn info(&self) -> Option<&Info> {
        self.loaded.as_ref()
    }

    /// Informations qui n'ont pas pu être lues, pour `health()` : une valeur
    /// inconnue est dite inconnue, jamais affichée comme vide.
    pub fn issues(&self) -> Vec<Issue> {
        let Some(info) = &self.loaded else {
            return vec![];
        };
        info.all()
            .into_iter()
            .filter_map(|(message, reading)| match reading {
                Reading::Unavailable(reason) => {
                    Some(Issue::warning(message).with_detail(reason.clone()))
                }
                Reading::Known(_) => None,
            })
            .collect()
    }
}

impl crate::Feature for SystemInfo {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        let facts = &inputs.facts;
        self.loaded = Some(Info {
            system: facts.os_name.clone(),
            version: facts.os_version.clone(),
            build: facts.build.clone(),
            channel: inputs.channel.clone(),
            generation: facts.generation.clone(),
            desktop: inputs.desktop.clone(),
        });
        Ok(())
    }

    fn unload(&mut self) {
        self.loaded = None;
    }

    fn has_pending_changes(&self) -> bool {
        false
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        vec![]
    }

    fn validate(&self) -> Vec<ValidationError> {
        vec![]
    }

    fn discard(&mut self) {}
}
