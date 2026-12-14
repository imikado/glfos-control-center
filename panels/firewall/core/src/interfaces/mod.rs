//! Fonctionnalité `interfaces` du panneau `firewall` (§4.8) : interfaces
//! réseau de confiance (liste, ajout, suppression).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::printable;
use domain::InterfacesSettings;

/// Section de `settings.json` de la fonctionnalité.
pub const SECTION: &str = "interfaces";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Interfaces {
    loaded: Option<InterfacesSettings>,
    current: Option<InterfacesSettings>,
}

impl Interfaces {
    /// Réglages courants (`None` : non chargé).
    pub fn settings(&self) -> Option<&InterfacesSettings> {
        self.current.as_ref()
    }

    /// Interfaces de confiance courantes.
    pub fn trusted(&self) -> &[String] {
        self.current.as_ref().map_or(&[], |s| s.trusted.as_slice())
    }

    /// Cas d'usage : ajoute une interface (nom nettoyé des espaces de bord).
    pub fn add(&mut self, name: &str) -> Result<(), ValidationError> {
        let name = name.trim();
        domain::validate_name(name)?;
        let Some(current) = &mut self.current else {
            return Err(ValidationError::new("The firewall is not loaded"));
        };
        if current.trusted.iter().any(|t| t == name) {
            return Err(
                ValidationError::new("The interface is already trusted").at(SECTION, "name")
            );
        }
        current.trusted.push(name.to_owned());
        Ok(())
    }

    /// Cas d'usage : retire l'interface `name`.
    pub fn remove(&mut self, name: &str) {
        if let Some(current) = &mut self.current {
            current.trusted.retain(|t| t != name);
        }
    }
}

impl crate::Feature for Interfaces {
    fn name(&self) -> &'static str {
        SECTION
    }

    fn load(&mut self, section: Option<&serde_json::Value>) -> Result<(), String> {
        let settings = match section {
            None => InterfacesSettings::default(),
            Some(value) => serde_json::from_value(value.clone()).map_err(|e| e.to_string())?,
        };
        if let Some(bad) = settings
            .trusted
            .iter()
            .find(|n| domain::validate_name(n).is_err())
        {
            return Err(format!("invalid interface name {}", printable(bad)));
        }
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
        let (Some(loaded), Some(current)) = (&self.loaded, &self.current) else {
            return vec![];
        };
        let change = |kind, text: String| ChangeDescription::new(kind, text).in_feature(SECTION);
        let added = current
            .trusted
            .iter()
            .filter(|t| !loaded.trusted.contains(t));
        let removed = loaded
            .trusted
            .iter()
            .filter(|t| !current.trusted.contains(t));
        added
            .map(|n| change(ChangeKind::Added, format!("Trusted interface added: {n}")))
            .chain(removed.map(|n| {
                change(
                    ChangeKind::Removed,
                    format!("Trusted interface removed: {n}"),
                )
            }))
            .collect()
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

    #[test]
    fn add_remove_discard() {
        let mut feature = Interfaces::default();
        assert!(feature.add("br0").is_err(), "pas chargé");
        feature.load(None).unwrap();
        feature.add(" docker0 ").unwrap();
        assert!(feature.add("docker0").is_err());
        assert!(feature.add("bad name").is_err());
        assert_eq!(feature.trusted(), ["docker0"]);
        assert_eq!(feature.pending_summary().len(), 1);
        let saved = feature.save().unwrap();
        feature.remove("docker0");
        assert!(!feature.has_pending_changes());
        feature.discard();

        let mut reloaded = Interfaces::default();
        reloaded.load(Some(&saved)).unwrap();
        reloaded.remove("docker0");
        assert_eq!(reloaded.pending_summary()[0].kind, ChangeKind::Removed);
        assert!(reloaded.validate().is_empty());
        assert!(reloaded.load(Some(&serde_json::json!({"x": 1}))).is_err());
        reloaded.unload();
        assert!(reloaded.settings().is_none());
    }
}
