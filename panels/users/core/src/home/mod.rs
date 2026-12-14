//! Fonctionnalité `home` du panneau `users` (§4.8) : dossier personnel d'un
//! compte supprimé, gardé ou effacé.
//!
//! - `domain/` : décisions, **sans E/S** ;
//! - `infrastructure/` : aucun adaptateur (l'effacement est une action root).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::Inputs;
use domain::HomeDecisions;

/// Nom de la fonctionnalité.
pub const NAME: &str = "home";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default)]
pub struct Home {
    decisions: HomeDecisions,
}

impl Home {
    /// Décisions (lecture, pour le plan et les pages).
    pub fn decisions(&self) -> &HomeDecisions {
        &self.decisions
    }

    pub(crate) fn decisions_mut(&mut self) -> &mut HomeDecisions {
        &mut self.decisions
    }
}

impl crate::Feature for Home {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        self.decisions.load(inputs.advanced.accounts_need_boot());
        Ok(())
    }

    fn unload(&mut self) {
        self.decisions.unload();
    }

    fn has_pending_changes(&self) -> bool {
        self.decisions.changed()
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let mut out: Vec<ChangeDescription> = self
            .decisions
            .homes_to_delete()
            .map(|name| {
                let summary = if self.decisions.deferred() {
                    format!("Personal folder of {name} kept (the account is removed at the next restart)")
                } else {
                    format!("Personal folder of {name} deleted")
                };
                ChangeDescription::new(ChangeKind::Removed, summary).in_feature(NAME)
            })
            .collect();
        out.sort_by(|a, b| a.summary.cmp(&b.summary));
        out
    }

    fn validate(&self) -> Vec<ValidationError> {
        vec![]
    }

    fn discard(&mut self) {
        self.decisions.discard();
    }
}
