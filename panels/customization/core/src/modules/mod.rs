//! Fonctionnalité `modules` du panneau `customization` (§4.8) : groupes et
//! applications activés.
//!
//! - `domain/` : entités, cas d'usage, **sans E/S** ;
//! - `infrastructure/` : adaptateurs (aucun).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::Inputs;
use domain::ModuleSet;

/// Nom de la fonctionnalité.
pub const NAME: &str = "modules";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default)]
pub struct Modules {
    set: ModuleSet,
}

impl Modules {
    /// Groupes et applications (lecture, pour les pages).
    pub fn set(&self) -> &ModuleSet {
        &self.set
    }

    /// Cas d'usage : active ou désactive une application.
    pub fn set_app(&mut self, group: &str, app: &str, value: bool) {
        self.set.set_app(group, app, value);
    }

    /// Cas d'usage : bascule un groupe entier.
    pub fn set_group(&mut self, group: &str, value: bool) {
        self.set.set_group(group, value);
    }

    /// Repart des préréglages d'un autre profil (appelé avec
    /// `CustomizationBackend::set_profile`).
    pub(crate) fn reseed_for(&mut self, profile: &str) {
        self.set.reseed_for(profile);
    }
}

impl crate::Feature for Modules {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        self.set.load(
            inputs.catalog.clone(),
            &inputs.profile,
            &inputs.state.overrides,
        );
        Ok(())
    }

    fn unload(&mut self) {
        self.set.unload();
    }

    fn has_pending_changes(&self) -> bool {
        self.set.changed()
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        self.set
            .changes()
            .into_iter()
            .map(|(group, app, on)| {
                let kind = if on {
                    ChangeKind::Added
                } else {
                    ChangeKind::Removed
                };
                let template = if on {
                    "Application enabled: {0} / {1}"
                } else {
                    "Application disabled: {0} / {1}"
                };
                ChangeDescription::templated(kind, template, [group, app]).in_feature(NAME)
            })
            .collect()
    }

    fn validate(&self) -> Vec<ValidationError> {
        self.set.validate()
    }

    fn discard(&mut self) {
        self.set.reset();
    }
}
