//! Fonctionnalité `hostname` du panneau `about` (§4.8) : nom de la machine.
//!
//! - `domain/` : entité, validation en direct, **sans E/S** ;
//! - `infrastructure/` : adaptateurs (aucun).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::Inputs;
use domain::{HostnameChoice, Problem};

/// Nom de la fonctionnalité.
pub const NAME: &str = "hostname";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default)]
pub struct Hostname {
    choice: HostnameChoice,
}

impl Hostname {
    /// Nom de la machine (lecture, pour les pages).
    pub fn choice(&self) -> &HostnameChoice {
        &self.choice
    }

    /// Cas d'usage : saisie du nom ; renvoie le problème, s'il y en a un.
    pub fn set(&mut self, text: &str) -> Option<Problem> {
        self.choice.set(text)
    }

    /// Cas d'usage : saisie abandonnée.
    pub fn forget_invalid(&mut self) {
        self.choice.forget_invalid();
    }
}

impl crate::Feature for Hostname {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        let stored = inputs
            .advanced
            .as_ref()
            .and_then(|a| a.text_entry())
            .and_then(|(entry, _)| inputs.state.advanced.values.get(&entry.id))
            .cloned();
        self.choice.load(
            inputs.advanced.clone(),
            stored,
            inputs.machine_name.clone(),
            inputs.locked.clone(),
        );
        Ok(())
    }

    fn unload(&mut self) {
        self.choice.unload();
    }

    fn has_pending_changes(&self) -> bool {
        self.choice.changed()
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        if !self.choice.changed() {
            return vec![];
        }
        let change = match self.choice.stored() {
            Some(name) => ChangeDescription::templated(
                ChangeKind::Modified,
                "Computer name set to {0}",
                [name],
            ),
            None => ChangeDescription::new(
                ChangeKind::Modified,
                "Computer name back to the installed one",
            ),
        };
        vec![change.in_feature(NAME)]
    }

    fn validate(&self) -> Vec<ValidationError> {
        self.choice
            .problem()
            .map(|problem| vec![ValidationError::new(problem.message()).at(NAME, "hostname")])
            .unwrap_or_default()
    }

    fn discard(&mut self) {
        self.choice.discard();
    }
}
