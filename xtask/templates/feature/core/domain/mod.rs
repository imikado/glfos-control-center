//! Domaine de la fonctionnalité `{{feature}}` : entités, validation et cas
//! d'usage, **sans E/S** (§4.1, §4.8).
//!
//! Interdit ici (`cargo xtask check-architecture`, `clippy.toml` de la
//! crate) : système de fichiers, processus, réseau, adaptateurs. Un accès au
//! système passe par un trait (port) déclaré ici et implémenté dans
//! `../infrastructure/`.

use glfos_panel_api::ValidationError;
use serde::{Deserialize, Serialize};

/// Réglages de la fonctionnalité (sa section de `settings.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct {{Feature}}Settings {
    /// Fonctionnalité activée.
    pub enabled: bool,
}

/// Valide des réglages ; une erreur bloque l'application (§3.3).
pub fn validate(settings: &{{Feature}}Settings) -> Vec<ValidationError> {
    let _ = settings;
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_are_valid() {
        let settings = {{Feature}}Settings::default();
        assert!(!settings.enabled);
        assert!(validate(&settings).is_empty());
    }
}
