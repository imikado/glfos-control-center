//! Fonctionnalité `presets` du panneau `firewall` (§4.8) : catalogue de
//! règles toutes faites par catégorie et reconnaissance de celles qui sont
//! déjà présentes.
//!
//! Le catalogue est une donnée (`catalog.json`). La section `presets` de
//! `settings.json` mémorise les presets ajoutés depuis cette page ; les
//! règles créées vivent dans la section `rules` (l'assemblage de `lib.rs`
//! les transmet, les fonctionnalités ne s'importent pas).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};
use serde::{Deserialize, Serialize};

/// Section de `settings.json` de la fonctionnalité.
pub const SECTION: &str = "presets";

/// Section `presets` de `settings.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetsSettings {
    /// Identifiants des presets ajoutés (dans l'ordre d'ajout).
    #[serde(default)]
    pub applied: Vec<String>,
}

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Presets {
    loaded: Option<PresetsSettings>,
    current: Option<PresetsSettings>,
}

impl Presets {
    /// Presets ajoutés (`None` : non chargé).
    pub fn settings(&self) -> Option<&PresetsSettings> {
        self.current.as_ref()
    }

    /// Cas d'usage : mémorise un preset ajouté. Un identifiant inconnu du
    /// catalogue est refusé.
    pub fn mark_applied(&mut self, id: &str) -> bool {
        let known = domain::catalog().find(id).is_some();
        match &mut self.current {
            Some(current) if known => {
                if !current.applied.iter().any(|a| a == id) {
                    current.applied.push(id.to_owned());
                }
                true
            }
            _ => false,
        }
    }
}

impl crate::Feature for Presets {
    fn name(&self) -> &'static str {
        SECTION
    }

    fn load(&mut self, section: Option<&serde_json::Value>) -> Result<(), String> {
        let settings = match section {
            None => PresetsSettings::default(),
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
        // Les règles créées figurent déjà dans le résumé de `rules`.
        match (&self.loaded, &self.current) {
            (Some(loaded), Some(current)) => current
                .applied
                .iter()
                .filter(|id| !loaded.applied.contains(id))
                .filter_map(|id| domain::catalog().find(id))
                .map(|p| {
                    ChangeDescription::templated(
                        ChangeKind::Added,
                        "Preset added: {0}",
                        [p.name.as_str()],
                    )
                    .in_feature(SECTION)
                })
                .collect(),
            _ => vec![],
        }
    }

    fn validate(&self) -> Vec<ValidationError> {
        self.current
            .as_ref()
            .map(|s| {
                s.applied
                    .iter()
                    .filter(|id| domain::catalog().find(id).is_none())
                    .map(|id| {
                        ValidationError::new(format!("Unknown preset {id:?}"))
                            .at(SECTION, "applied")
                    })
                    .collect()
            })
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

    #[test]
    fn load_mark_discard() {
        let mut feature = Presets::default();
        assert!(!feature.mark_applied("ssh"), "pas chargé");
        feature.load(None).unwrap();
        assert!(feature.mark_applied("ssh"));
        assert!(feature.mark_applied("ssh"), "idempotent");
        assert!(!feature.mark_applied("nope"));
        assert!(feature.has_pending_changes());
        assert_eq!(feature.pending_summary().len(), 1);
        assert!(feature.validate().is_empty());
        let saved = feature.save().unwrap();
        assert_eq!(saved, serde_json::json!({"applied": ["ssh"]}));
        feature.discard();
        assert!(!feature.has_pending_changes());

        let mut reloaded = Presets::default();
        reloaded.load(Some(&saved)).unwrap();
        assert_eq!(reloaded.settings().unwrap().applied, ["ssh"]);
        reloaded
            .load(Some(&serde_json::json!({"applied": ["ghost"]})))
            .unwrap();
        assert_eq!(reloaded.validate().len(), 1);
        assert!(reloaded.load(Some(&serde_json::json!({"x": 1}))).is_err());
        reloaded.unload();
        assert!(reloaded.settings().is_none());
    }
}
