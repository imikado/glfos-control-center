//! Domaine de la fonctionnalité `message` : entité et validation, sans E/S.

use glfos_panel_api::ValidationError;
use serde::{Deserialize, Serialize};

/// Longueur maximale du message (caractères).
pub const MAX_MESSAGE_LEN: usize = 200;

/// Réglages du panneau de démonstration (section `main` de `settings.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoSettings {
    /// Le module généré écrit-il `/etc/glfos-demo.txt` ?
    pub enabled: bool,
    /// Contenu du fichier.
    pub message: String,
}

impl Default for DemoSettings {
    fn default() -> Self {
        DemoSettings {
            enabled: false,
            message: String::from("Hello from GLF OS"),
        }
    }
}

/// Valide un message : non vide, au plus [`MAX_MESSAGE_LEN`] caractères, sans
/// caractère de contrôle. Le message est échappé à la génération : la
/// validation sert l'utilisateur, pas la sécurité du Nix produit.
pub fn validate_message(message: &str) -> Result<(), ValidationError> {
    let error = |text: &str| Err(ValidationError::new(text).at("message", "text"));
    if message.trim().is_empty() {
        return error("The message cannot be empty");
    }
    if message.chars().count() > MAX_MESSAGE_LEN {
        return error("The message is too long");
    }
    if message.chars().any(char::is_control) {
        return error("The message cannot contain control characters");
    }
    Ok(())
}

/// Valide des réglages complets (le message n'est exigé que si activé).
pub fn validate(settings: &DemoSettings) -> Result<(), Vec<ValidationError>> {
    if settings.enabled {
        validate_message(&settings.message).map_err(|e| vec![e])
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_validation() {
        assert!(validate_message("Bonjour à tous").is_ok());
        assert!(validate_message("  ").is_err());
        assert!(validate_message("a\nb").is_err());
        assert!(validate_message(&"é".repeat(MAX_MESSAGE_LEN)).is_ok());
        assert!(validate_message(&"é".repeat(MAX_MESSAGE_LEN + 1)).is_err());
    }

    #[test]
    fn disabled_settings_skip_message_check() {
        let s = DemoSettings {
            enabled: false,
            message: String::new(),
        };
        assert!(validate(&s).is_ok());
        let s = DemoSettings { enabled: true, ..s };
        assert_eq!(validate(&s).unwrap_err()[0].field.as_deref(), Some("text"));
    }
}
