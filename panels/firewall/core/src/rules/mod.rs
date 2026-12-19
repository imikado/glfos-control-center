//! Fonctionnalité `rules` du panneau `firewall` (§4.8) : interrupteur du
//! pare-feu et règles (ajout, modification, suppression, activation
//! individuelle).
//!
//! - `domain/` : entités, validation, **sans E/S** ;
//! - `infrastructure/` : vide, la fonctionnalité ne lit que `settings.json`.

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::Rule;
use domain::RulesSettings;

/// Section de `settings.json` de la fonctionnalité.
pub const SECTION: &str = "rules";

/// État de la fonctionnalité : réglages chargés et réglages courants
/// (`None` tant que le panneau n'est pas chargé, ou s'il est en `Degraded`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    loaded: Option<RulesSettings>,
    current: Option<RulesSettings>,
}

impl Rules {
    /// Réglages courants.
    pub fn settings(&self) -> Option<&RulesSettings> {
        self.current.as_ref()
    }

    /// Règles courantes.
    pub fn items(&self) -> &[Rule] {
        self.current.as_ref().map_or(&[], |s| s.items.as_slice())
    }

    /// Cas d'usage : active ou désactive le pare-feu.
    pub fn set_enabled(&mut self, enabled: bool) {
        if let Some(current) = &mut self.current {
            current.enable = enabled;
        }
    }

    /// Cas d'usage : ajoute une règle (refusée si invalide ou en double).
    /// Renvoie son indice.
    pub fn add(&mut self, rule: Rule) -> Result<usize, ValidationError> {
        let Some(current) = &mut self.current else {
            return Err(ValidationError::new("The firewall is not loaded"));
        };
        domain::validate_against(&rule, &current.items)?;
        current.items.push(rule);
        Ok(current.items.len() - 1)
    }

    /// Cas d'usage : remplace la règle d'indice `index`.
    pub fn update(&mut self, index: usize, rule: Rule) -> Result<(), ValidationError> {
        let Some(current) = &mut self.current else {
            return Err(ValidationError::new("The firewall is not loaded"));
        };
        if index >= current.items.len() {
            return Err(ValidationError::new("The rule does not exist"));
        }
        let others: Vec<Rule> = current
            .items
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, r)| r.clone())
            .collect();
        domain::validate_against(&rule, &others)?;
        current.items[index] = rule;
        Ok(())
    }

    /// Cas d'usage : supprime la règle d'indice `index`.
    pub fn remove(&mut self, index: usize) -> Option<Rule> {
        let current = self.current.as_mut()?;
        (index < current.items.len()).then(|| current.items.remove(index))
    }

    /// Cas d'usage : active ou désactive une règle.
    pub fn set_rule_enabled(&mut self, index: usize, enabled: bool) {
        if let Some(rule) = self.current.as_mut().and_then(|c| c.items.get_mut(index)) {
            rule.enabled = enabled;
        }
    }

    /// Cas d'usage : ajoute plusieurs règles (presets), en ignorant celles
    /// dont le protocole et les ports existent déjà. Renvoie le nombre de
    /// règles ajoutées.
    pub fn add_many(&mut self, rules: Vec<Rule>) -> usize {
        let Some(current) = &mut self.current else {
            return 0;
        };
        let mut added = 0;
        for rule in rules {
            if domain::validate_against(&rule, &current.items).is_ok() {
                current.items.push(rule);
                added += 1;
            }
        }
        added
    }
}

impl crate::Feature for Rules {
    fn name(&self) -> &'static str {
        SECTION
    }

    fn load(&mut self, section: Option<&serde_json::Value>) -> Result<(), String> {
        let settings = match section {
            None => RulesSettings::default(),
            Some(value) => serde_json::from_value(value.clone()).map_err(|e| e.to_string())?,
        };
        if settings.items.iter().any(|r| r.name.contains('\0')) {
            return Err("a rule name contains a NUL character".into());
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
        let change = |kind, template: &'static str, name: &str| {
            ChangeDescription::templated(kind, template, [name]).in_feature(SECTION)
        };
        let mut out = Vec::new();
        if loaded.enable != current.enable {
            let text = if current.enable {
                "Firewall enabled"
            } else {
                "Firewall disabled"
            };
            out.push(ChangeDescription::new(ChangeKind::Modified, text).in_feature(SECTION));
        }
        for rule in &current.items {
            if loaded.items.contains(rule) {
                continue;
            }
            let kind = if loaded.items.iter().any(|r| r.name == rule.name) {
                ChangeKind::Modified
            } else {
                ChangeKind::Added
            };
            let template = if kind == ChangeKind::Added {
                "Rule added: {0}"
            } else {
                "Rule modified: {0}"
            };
            let mut c = change(kind, template, &rule.name);
            if rule.enabled {
                c.detail = Some(rule.label());
            } else {
                c = c.with_templated_detail("{0} (disabled)", [rule.label()]);
            }
            out.push(c);
        }
        for rule in &loaded.items {
            if !current.items.iter().any(|r| r.name == rule.name) {
                let mut c = change(ChangeKind::Removed, "Rule removed: {0}", &rule.name);
                c.detail = Some(rule.label());
                out.push(c);
            }
        }
        out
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
    use crate::shared::{PortSpec, Protocol};
    use crate::Feature;

    fn ssh() -> Rule {
        Rule::new("SSH", Protocol::Tcp, PortSpec::Single(22))
    }

    #[test]
    fn load_change_discard() {
        let mut feature = Rules::default();
        assert!(feature.settings().is_none());
        assert!(feature.add(ssh()).is_err(), "pas chargé");
        feature.load(None).unwrap();
        assert!(!feature.has_pending_changes());

        feature.set_enabled(false);
        assert_eq!(feature.add(ssh()), Ok(0));
        assert!(feature.add(ssh()).is_err(), "doublon");
        assert!(feature.has_pending_changes());
        assert_eq!(feature.pending_summary().len(), 2);
        assert!(feature.validate().is_empty());
        let saved = feature.save().unwrap();

        feature.discard();
        assert!(!feature.has_pending_changes());
        assert!(feature.items().is_empty());

        let mut reloaded = Rules::default();
        reloaded.load(Some(&saved)).unwrap();
        assert_eq!(reloaded.items(), &[ssh()]);
        assert!(!reloaded.settings().unwrap().enable);

        assert!(reloaded
            .load(Some(&serde_json::json!({ "unknown": 1 })))
            .is_err());
        reloaded.unload();
        assert!(reloaded.settings().is_none());
    }

    #[test]
    fn edit_toggle_remove_and_summary() {
        let mut feature = Rules::default();
        feature
            .load(Some(&serde_json::json!({"items": [ssh()]})))
            .unwrap();
        let mut renamed = ssh();
        renamed.protocol = Protocol::Both;
        feature.update(0, renamed).unwrap();
        assert!(feature.update(5, ssh()).is_err());
        assert_eq!(feature.pending_summary()[0].kind, ChangeKind::Modified);
        feature.set_rule_enabled(0, false);
        assert!(!feature.items()[0].enabled);
        assert!(feature.remove(3).is_none());
        assert!(feature.remove(0).is_some());
        assert_eq!(feature.pending_summary()[0].kind, ChangeKind::Removed);
    }

    #[test]
    fn add_many_skips_duplicates() {
        let mut feature = Rules::default();
        feature.load(None).unwrap();
        feature.add(ssh()).unwrap();
        let other = Rule::new("DNS", Protocol::Udp, PortSpec::Single(53));
        assert_eq!(feature.add_many(vec![ssh(), other]), 1);
    }
}
