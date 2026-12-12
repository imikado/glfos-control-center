//! Disponibilité et problèmes d'un panneau (spec §4.3, §5.8 « Pannes de lecture »).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Gravité d'un [`Issue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Information (ex. « modifications manuelles reprises dans firewall.nix »).
    Info,
    /// Le panneau fonctionne, mais quelque chose mérite l'attention
    /// (prérequis manquant, fichier régénéré à la prochaine application).
    Warning,
    /// Le panneau ne peut pas produire de contribution (lecture impossible,
    /// format inconnu, version future).
    Error,
}

/// Problème signalé par un panneau : prérequis manquant, fichier illisible,
/// modification manuelle reprise… (spec §4.3, §4.5).
///
/// Les messages sont des textes déjà traduits pour l'affichage ; `detail`
/// porte le texte technique (message d'erreur brut, diff), affiché replié.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    /// Gravité.
    pub severity: Severity,
    /// Message court, lisible par l'utilisateur.
    pub message: String,
    /// Fichier concerné (chemin système réel, affiché à l'utilisateur, §5.8).
    pub path: Option<PathBuf>,
    /// Détail technique facultatif (erreur brute, diff).
    pub detail: Option<String>,
}

impl Issue {
    /// Problème sans fichier ni détail.
    pub fn new(severity: Severity, message: impl Into<String>) -> Self {
        Issue {
            severity,
            message: message.into(),
            path: None,
            detail: None,
        }
    }

    /// Erreur bloquante (raccourci de [`Issue::new`]).
    pub fn error(message: impl Into<String>) -> Self {
        Issue::new(Severity::Error, message)
    }

    /// Avertissement (raccourci de [`Issue::new`]).
    pub fn warning(message: impl Into<String>) -> Self {
        Issue::new(Severity::Warning, message)
    }

    /// Ajoute le fichier concerné.
    pub fn with_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Ajoute un détail technique.
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// Disponibilité d'un panneau, calculée au chargement (spec §4.3, §4.7).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state", content = "detail", rename_all = "snake_case")]
pub enum Availability {
    /// Le panneau fonctionne normalement.
    #[default]
    Available,
    /// Le panneau est masqué de la barre latérale (service absent, ex.
    /// Processeur sans `scx_loader`). Le texte explique pourquoi, pour les journaux.
    Hidden(String),
    /// Le panneau est affiché avec ses erreurs et **refuse de produire une
    /// contribution** tant que la lecture n'a pas réussi. Une erreur de lecture
    /// n'est jamais remplacée par un état vide (§4.3).
    Degraded(Vec<Issue>),
}

impl Availability {
    /// Vrai si le panneau peut produire une contribution.
    pub fn is_available(&self) -> bool {
        matches!(self, Availability::Available)
    }
}
