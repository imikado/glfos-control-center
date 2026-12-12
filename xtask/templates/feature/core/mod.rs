//! Fonctionnalité `{{feature}}` du panneau `{{id}}` (§4.8).
//!
//! - `domain/` : entités, validation, cas d'usage, **sans E/S** ;
//! - `infrastructure/` : adaptateurs des ports propres à la fonctionnalité.
//!
//! Elle n'importe pas les internes d'une autre fonctionnalité : ce qui est
//! partagé dans le panneau va dans `shared/` (`cargo xtask check-architecture`).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use domain::{{Feature}}Settings;

/// Section de `settings.json` de la fonctionnalité.
pub const SECTION: &str = "{{feature}}";

/// État de la fonctionnalité : réglages chargés et réglages courants
/// (`None` tant que le panneau n'est pas chargé, ou s'il est en `Degraded`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct {{Feature}} {
    loaded: Option<{{Feature}}Settings>,
    current: Option<{{Feature}}Settings>,
}

impl {{Feature}} {
    /// Réglages courants.
    pub fn settings(&self) -> Option<&{{Feature}}Settings> {
        self.current.as_ref()
    }

    /// Cas d'usage : activer ou désactiver la fonctionnalité.
    pub fn set_enabled(&mut self, enabled: bool) {
        if let Some(current) = &mut self.current {
            current.enabled = enabled;
        }
    }
}

impl crate::Feature for {{Feature}} {
    fn name(&self) -> &'static str {
        SECTION
    }

    fn load(&mut self, section: Option<&serde_json::Value>) -> Result<(), String> {
        let settings = match section {
            None => {{Feature}}Settings::default(),
            Some(value) => serde_json::from_value(value.clone()).map_err(|e| e.to_string())?,
        };
        self.loaded = Some(settings.clone());
        self.current = Some(settings);
        Ok(())
    }

    fn unload(&mut self) {
        *self = Self::default();
    }

    fn save(&self) -> Result<serde_json::Value, String> {
        let settings = self.current.clone().unwrap_or_default();
        serde_json::to_value(settings).map_err(|e| e.to_string())
    }

    fn has_pending_changes(&self) -> bool {
        self.current != self.loaded
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        match (&self.loaded, &self.current) {
            (Some(loaded), Some(current)) if loaded.enabled != current.enabled => {
                let summary = if current.enabled {
                    "{{feature_title}} enabled"
                } else {
                    "{{feature_title}} disabled"
                };
                vec![ChangeDescription::new(ChangeKind::Modified, summary).in_feature(SECTION)]
            }
            _ => vec![],
        }
    }

    fn validate(&self) -> Vec<ValidationError> {
        self.current
            .as_ref()
            .map(domain::validate)
            .unwrap_or_default()
    }

    fn discard(&mut self) {
        self.current = self.loaded.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Feature;

    /// Test de fumée de la fonctionnalité, généré par `cargo xtask`.
    #[test]
    fn load_change_discard() {
        let mut feature = {{Feature}}::default();
        assert!(feature.settings().is_none());
        feature.load(None).unwrap();
        assert!(!feature.has_pending_changes());

        feature.set_enabled(true);
        assert!(feature.has_pending_changes());
        assert_eq!(feature.pending_summary().len(), 1);
        assert!(feature.validate().is_empty());
        let saved = feature.save().unwrap();

        feature.discard();
        assert!(!feature.has_pending_changes());

        // La section écrite se relit à l'identique.
        let mut reloaded = {{Feature}}::default();
        reloaded.load(Some(&saved)).unwrap();
        assert_eq!(reloaded.settings().map(|s| s.enabled), Some(true));

        assert!(reloaded.load(Some(&serde_json::json!({ "unknown": 1 }))).is_err());
        reloaded.unload();
        assert!(reloaded.settings().is_none());
    }
}
