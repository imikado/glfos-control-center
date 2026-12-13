//! Domaine de la fonctionnalité `interfaces` : interfaces réseau de
//! confiance (`networking.firewall.trustedInterfaces`), sans E/S.

use glfos_panel_api::ValidationError;
use serde::{Deserialize, Serialize};

/// Longueur maximale d'un nom d'interface Linux (`IFNAMSIZ` - 1).
pub const MAX_NAME_LEN: usize = 15;

/// Interfaces proposées à l'ajout : nom, description (msgid gettext).
pub const SUGGESTIONS: &[(&str, &str)] = &[
    ("docker0", "Docker"),
    ("virbr0", "Libvirt / QEMU"),
    ("br0", "Network bridge"),
];

/// Section `interfaces` de `settings.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterfacesSettings {
    /// Interfaces de confiance, dans l'ordre d'ajout.
    #[serde(default)]
    pub trusted: Vec<String>,
}

fn error(text: &str) -> ValidationError {
    ValidationError::new(text).at("interfaces", "name")
}

/// Valide un nom d'interface : non vide, au plus 15 caractères, sans espace
/// ni `/`, `"` ou `\`.
pub fn validate_name(name: &str) -> Result<(), ValidationError> {
    if name.is_empty() {
        return Err(error("The interface name cannot be empty"));
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(error(
            "The interface name is too long (15 characters at most)",
        ));
    }
    if name
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '/' | '"' | '\\' | '$'))
    {
        return Err(error("The interface name contains forbidden characters"));
    }
    Ok(())
}

/// Valide la liste : chaque nom, sans doublon.
pub fn validate(settings: &InterfacesSettings) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    for (index, name) in settings.trusted.iter().enumerate() {
        if let Err(e) = validate_name(name) {
            errors.push(e);
        } else if settings.trusted[..index].contains(name) {
            errors.push(error("The interface is already trusted"));
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(validate_name("docker0").is_ok());
        assert!(validate_name("br-1234567890ab").is_ok());
        assert!(validate_name("").is_err());
        assert!(validate_name("a b").is_err());
        assert!(validate_name("a\"b").is_err());
        assert!(validate_name("0123456789abcdef").is_err());
    }

    #[test]
    fn duplicates() {
        let settings = InterfacesSettings {
            trusted: vec!["br0".into(), "br0".into()],
        };
        assert_eq!(validate(&settings).len(), 1);
    }
}
