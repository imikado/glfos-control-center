//! Informations en lecture seule : une valeur lue, ou la raison pour laquelle
//! elle ne l'a pas été. Jamais une chaîne vide présentée comme une valeur
//! (§4.3).

/// Une information du système, lue ou non.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// Valeur lue.
    Known(String),
    /// Lecture impossible : raison (en anglais, pour le diagnostic).
    Unavailable(String),
}

impl Reading {
    /// Valeur connue, non vide ; sinon `Unavailable(reason)`.
    pub fn from_text(value: Option<String>, reason: &str) -> Self {
        match value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
            Some(value) => Reading::Known(value),
            None => Reading::Unavailable(reason.to_owned()),
        }
    }

    /// Valeur, si elle est connue.
    pub fn value(&self) -> Option<&str> {
        match self {
            Reading::Known(v) => Some(v),
            Reading::Unavailable(_) => None,
        }
    }

    /// Vrai si la valeur est connue.
    pub fn is_known(&self) -> bool {
        matches!(self, Reading::Known(_))
    }
}

/// Informations lues, brutes, avant interprétation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// `PRETTY_NAME` de `/etc/os-release` (ex. « GLF-OS (Rising) 26.11 »).
    pub os_name: Reading,
    /// `VERSION_ID` de `/etc/os-release`.
    pub os_version: Reading,
    /// `BUILD_ID` de `/etc/os-release`.
    pub build: Reading,
    /// Numéro de la génération NixOS courante.
    pub generation: Reading,
}
