//! Domaine de la fonctionnalité `rules` : règles de pare-feu, validation,
//! sans E/S (§4.1, §4.8).

use glfos_panel_api::ValidationError;
use serde::{Deserialize, Serialize};

use crate::shared::Rule;

/// Longueur maximale du nom d'une règle (caractères).
pub const MAX_NAME_LEN: usize = 80;

fn yes() -> bool {
    true
}

/// Section `rules` de `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulesSettings {
    /// Pare-feu activé (`networking.firewall.enable`).
    #[serde(default = "yes")]
    pub enable: bool,
    /// Règles, dans l'ordre d'affichage, désactivées comprises.
    #[serde(default)]
    pub items: Vec<Rule>,
}

impl Default for RulesSettings {
    fn default() -> Self {
        RulesSettings {
            enable: true,
            items: Vec::new(),
        }
    }
}

fn error(text: &str, field: &str) -> ValidationError {
    ValidationError::new(text).at("rules", field)
}

/// Valide une règle seule : nom non vide, ports de 1 à 65535, plage
/// croissante, au moins un port.
pub fn validate_rule(rule: &Rule) -> Result<(), ValidationError> {
    let name = rule.name.trim();
    if name.is_empty() {
        return Err(error("The rule needs a name", "name"));
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(error("The rule name is too long", "name"));
    }
    if name.chars().any(char::is_control) {
        return Err(error(
            "The rule name cannot contain control characters",
            "name",
        ));
    }
    rule.ports.check().map_err(|m| error(&m, "ports"))
}

/// Valide une règle parmi les autres : une règle de même protocole et de
/// mêmes ports que l'une des `others` est un doublon (écart voulu avec
/// l'ancienne application, spec §6.1).
pub fn validate_against(rule: &Rule, others: &[Rule]) -> Result<(), ValidationError> {
    validate_rule(rule)?;
    if others.iter().any(|other| other.same_target(rule)) {
        return Err(error(
            "A rule with the same protocol and ports exists",
            "ports",
        ));
    }
    Ok(())
}

/// Valide toutes les règles et les doublons entre elles.
pub fn validate(settings: &RulesSettings) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    for (index, rule) in settings.items.iter().enumerate() {
        if let Err(e) = validate_rule(rule) {
            errors.push(e);
            continue;
        }
        if settings.items[..index].iter().any(|o| o.same_target(rule)) {
            let mut e = error("A rule with the same protocol and ports exists", "ports");
            e.message = format!("{}: {}", rule.name, e.message);
            errors.push(e);
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::{PortSpec, Protocol};

    fn rule(name: &str, p: Protocol, ports: PortSpec) -> Rule {
        Rule::new(name, p, ports)
    }

    #[test]
    fn validates_one_rule() {
        assert!(validate_rule(&rule("SSH", Protocol::Tcp, PortSpec::Single(22))).is_ok());
        assert!(validate_rule(&rule(" ", Protocol::Tcp, PortSpec::Single(22))).is_err());
        assert!(validate_rule(&rule("x", Protocol::Tcp, PortSpec::Single(0))).is_err());
        assert!(validate_rule(&rule("x", Protocol::Udp, PortSpec::Range(9, 3))).is_err());
        let long = "a".repeat(MAX_NAME_LEN + 1);
        assert!(validate_rule(&rule(&long, Protocol::Udp, PortSpec::Single(1))).is_err());
        assert!(validate_rule(&rule("a\nb", Protocol::Udp, PortSpec::Single(1))).is_err());
    }

    #[test]
    fn duplicates_are_refused() {
        let a = rule("A", Protocol::Tcp, PortSpec::Single(22));
        let b = rule("B", Protocol::Tcp, PortSpec::Single(22));
        let c = rule("C", Protocol::Udp, PortSpec::Single(22));
        assert!(validate_against(&b, std::slice::from_ref(&a)).is_err());
        assert!(validate_against(&c, std::slice::from_ref(&a)).is_ok());
        let settings = RulesSettings {
            enable: true,
            items: vec![a, b, c],
        };
        assert_eq!(validate(&settings).len(), 1);
    }

    #[test]
    fn default_is_enabled_and_empty() {
        let settings: RulesSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, RulesSettings::default());
        assert!(settings.enable && settings.items.is_empty());
    }
}
