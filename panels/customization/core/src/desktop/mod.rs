//! Fonctionnalité `desktop` du panneau `customization` (§4.8) : bureau.
//!
//! - `domain/` : entités, validation, **sans E/S** ;
//! - `infrastructure/` : adaptateurs (aucun).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::Inputs;
use domain::DesktopChoice;

/// Nom de la fonctionnalité.
pub const NAME: &str = "desktop";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default)]
pub struct Desktop {
    choice: DesktopChoice,
}

impl Desktop {
    /// Le bureau (lecture, pour les pages).
    pub fn choice(&self) -> &DesktopChoice {
        &self.choice
    }

    /// Cas d'usage : choisit le bureau.
    pub fn select(&mut self, desktop: &str) -> bool {
        self.choice.select(desktop)
    }
}

impl crate::Feature for Desktop {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        self.choice
            .load(inputs.catalog.clone(), inputs.desktop.clone());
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
        vec![ChangeDescription::new(
            ChangeKind::Modified,
            format!(
                "Desktop: {} → {} (takes effect after a restart)",
                self.choice.loaded(),
                self.choice.current()
            ),
        )
        .in_feature(NAME)]
    }

    fn validate(&self) -> Vec<ValidationError> {
        self.choice.validate()
    }

    fn discard(&mut self) {
        self.choice.reset();
    }
}
