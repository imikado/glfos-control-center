//! Fonctionnalité `profile` du panneau `customization` (§4.8) : choix du
//! profil (preset de groupes d'applications).
//!
//! - `domain/` : entités, validation, cas d'usage, **sans E/S** ;
//! - `infrastructure/` : adaptateurs (aucun : tout vient des fichiers lus).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::Inputs;
use domain::ProfileChoice;

/// Nom de la fonctionnalité.
pub const NAME: &str = "profile";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    choice: ProfileChoice,
}

impl Profile {
    /// Le profil (lecture, pour les pages).
    pub fn choice(&self) -> &ProfileChoice {
        &self.choice
    }

    /// Choisit un profil. Passer par `CustomizationBackend::set_profile`, qui
    /// repart aussi des préréglages du profil pour les applications.
    pub(crate) fn select(&mut self, profile: &str) -> bool {
        self.choice.select(profile)
    }
}

impl crate::Feature for Profile {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        self.choice
            .load(inputs.catalog.clone(), inputs.profile.clone());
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
                "Profile: {} → {}",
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
