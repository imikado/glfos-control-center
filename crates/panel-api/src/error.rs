//! Erreurs du contrat des panneaux.

use std::path::PathBuf;

use crate::change::ValidationError;
use crate::status::Issue;

/// Erreur d'un panneau (chargement, contribution, migration).
///
/// `Send + 'static` : elle traverse le thread de travail de [`LoadJob`](crate::LoadJob).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PanelError {
    /// Fonction pas encore écrite (squelettes de la vague 0 : jamais de `todo!()`).
    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),
    /// Lecture d'un fichier ou d'une source système impossible : le panneau
    /// passe en `Degraded` (§4.3, §5.8).
    #[error("cannot read {path}: {message}")]
    Read {
        /// Fichier concerné.
        path: PathBuf,
        /// Message d'erreur.
        message: String,
    },
    /// Contenu lu mais non reconnu (JSON illisible, `.nix` hors modèle,
    /// `data_version` future…).
    #[error("cannot understand {path}: {message}")]
    Parse {
        /// Fichier concerné.
        path: PathBuf,
        /// Message d'erreur.
        message: String,
    },
    /// Le panneau n'a pas encore été chargé (`on_loaded` pas appelé).
    #[error("panel not loaded yet")]
    NotLoaded,
    /// Le panneau est en `Degraded` et refuse de produire une contribution.
    #[error("panel is degraded")]
    Degraded(Vec<Issue>),
    /// Validation échouée (§3.3, point 4).
    #[error("invalid changes")]
    Invalid(Vec<ValidationError>),
    /// Le résultat passé à `on_loaded` n'est pas celui attendu par le panneau.
    #[error("unexpected load result type")]
    UnexpectedLoaded,
    /// Autre erreur.
    #[error("{0}")]
    Other(String),
}

/// Refus d'une action root par le [`PrivilegedHandler`](crate::PrivilegedHandler)
/// du panneau : action inconnue, champ invalide, secret manquant (spec §5.2).
/// Un seul refus fait échouer **tout** le plan.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("action refused by panel {panel}: {reason}")]
pub struct Refusal {
    /// Panneau dont le handler refuse l'action.
    pub panel: String,
    /// Raison, en anglais (journal du helper ; jamais de secret).
    pub reason: String,
}

impl Refusal {
    /// Construit un refus.
    pub fn new(panel: impl Into<String>, reason: impl Into<String>) -> Self {
        Refusal {
            panel: panel.into(),
            reason: reason.into(),
        }
    }
}

/// Échec de l'exécution d'une action root (spec §5.8 : présenté comme un
/// avertissement ciblé si la reconstruction a réussi).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActionError {
    /// Fonction pas encore écrite.
    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),
    /// Erreur d'entrée/sortie sur un fichier.
    #[error("{path}: {message}")]
    Io {
        /// Fichier concerné.
        path: PathBuf,
        /// Message d'erreur.
        message: String,
    },
    /// Programme externe en échec.
    #[error("{program} failed ({status}): {stderr}")]
    Command {
        /// Programme lancé (chemin absolu).
        program: PathBuf,
        /// Code de sortie, ou description du signal.
        status: String,
        /// Fin de la sortie d'erreur (sans secret).
        stderr: String,
    },
    /// Opération refusée par le système root (hors zone, lien symbolique…).
    #[error("operation refused: {0}")]
    Refused(String),
    /// Autre erreur.
    #[error("{0}")]
    Other(String),
}
