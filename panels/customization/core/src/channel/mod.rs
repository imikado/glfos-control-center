//! Fonctionnalité `channel` du panneau `customization` (§4.8) : canal GLF OS.
//!
//! - `domain/` : entités, validation, **sans E/S** ;
//! - `infrastructure/` : adaptateurs (aucun) ; la réécriture de `flake.nix` est
//!   faite par `glfos_nix::flake::rewrite_channel`, dans la contribution.

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::Inputs;
use domain::ChannelChoice;

/// Nom de la fonctionnalité.
pub const NAME: &str = "channel";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default)]
pub struct Channel {
    choice: ChannelChoice,
}

impl Channel {
    /// Le canal (lecture, pour les pages).
    pub fn choice(&self) -> &ChannelChoice {
        &self.choice
    }

    /// Cas d'usage : choisit le canal.
    pub fn select(&mut self, channel: &str) -> bool {
        self.choice.select(channel)
    }
}

impl crate::Feature for Channel {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        self.choice
            .load(inputs.channel.clone(), inputs.channel_supported);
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
                "Channel: {} → {} (takes effect after a restart)",
                self.choice.loaded().unwrap_or("?"),
                self.choice.current().unwrap_or("?")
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
