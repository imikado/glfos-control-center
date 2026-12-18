//! Fonctionnalité `advanced` du panneau `customization` (§4.8) : mode avancé.
//!
//! - `domain/` : entités, validation, **sans E/S** ;
//! - `infrastructure/` : adaptateurs (aucun).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::Inputs;
use domain::AdvancedChoices;

/// Nom de la fonctionnalité.
pub const NAME: &str = "advanced";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default)]
pub struct Advanced {
    choices: AdvancedChoices,
}

impl Advanced {
    /// Choix avancés (lecture, pour les pages).
    pub fn choices(&self) -> &AdvancedChoices {
        &self.choices
    }

    /// Cas d'usage : coche ou décoche le mode avancé.
    pub fn set_mode(&mut self, on: bool) {
        self.choices.set_mode(on);
    }

    /// Cas d'usage : choisit la valeur d'un réglage.
    pub fn set_value(&mut self, id: &str, value: &str) -> bool {
        self.choices.set_value(id, value)
    }
}

impl crate::Feature for Advanced {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        self.choices
            .load(inputs.advanced.clone(), &inputs.state.advanced);
        Ok(())
    }

    fn unload(&mut self) {
        self.choices.unload();
    }

    fn has_pending_changes(&self) -> bool {
        self.choices.changed()
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let (before, after) = (self.choices.loaded(), self.choices.current());
        let mut out = Vec::new();
        if before.mode != after.mode {
            let on = after.mode == Some(true);
            out.push(
                ChangeDescription::new(
                    ChangeKind::Modified,
                    if on {
                        "Advanced mode turned on"
                    } else {
                        "Advanced mode turned off"
                    },
                )
                .in_feature(NAME),
            );
        }
        for (id, value) in &after.values {
            if before.values.get(id) != Some(value) {
                out.push(
                    ChangeDescription::templated(
                        ChangeKind::Modified,
                        "Advanced setting {0}: {1}",
                        [id.to_string(), value.to_string()],
                    )
                    .in_feature(NAME),
                );
            }
        }
        out
    }

    fn validate(&self) -> Vec<ValidationError> {
        self.choices.validate()
    }

    fn discard(&mut self) {
        self.choices.reset();
    }
}
