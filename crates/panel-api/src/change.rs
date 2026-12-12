//! Résumé des modifications en attente et erreurs de validation (spec §3.3).

use serde::{Deserialize, Serialize};

/// Nature d'une modification en attente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// Élément ajouté (règle, montage, partage…).
    Added,
    /// Élément modifié.
    Modified,
    /// Élément supprimé.
    Removed,
    /// Reprise d'un ancien format (§4.6), listée fichier par fichier.
    Migration,
}

/// Une ligne du résumé « Voir » des modifications en attente (spec §3.3, point 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeDescription {
    /// Nature de la modification.
    pub kind: ChangeKind,
    /// Fonctionnalité du panneau concernée (§4.8), ex. `rules`.
    pub feature: Option<String>,
    /// Texte lisible, déjà traduit (ex. « Règle « SSH » ajoutée »).
    pub summary: String,
    /// Détail facultatif (valeurs avant/après).
    pub detail: Option<String>,
}

impl ChangeDescription {
    /// Modification sans fonctionnalité ni détail.
    pub fn new(kind: ChangeKind, summary: impl Into<String>) -> Self {
        ChangeDescription {
            kind,
            feature: None,
            summary: summary.into(),
            detail: None,
        }
    }

    /// Rattache la modification à une fonctionnalité.
    pub fn in_feature(mut self, feature: impl Into<String>) -> Self {
        self.feature = Some(feature.into());
        self
    }
}

/// Erreur de validation : bloque l'application et renvoie au panneau fautif
/// (spec §3.3, point 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct ValidationError {
    /// Fonctionnalité concernée (§4.8).
    pub feature: Option<String>,
    /// Champ ou élément concerné (identifiant stable, pour placer le message
    /// sous la bonne ligne du formulaire, §7).
    pub field: Option<String>,
    /// Message lisible, déjà traduit.
    pub message: String,
}

impl ValidationError {
    /// Erreur sans fonctionnalité ni champ.
    pub fn new(message: impl Into<String>) -> Self {
        ValidationError {
            feature: None,
            field: None,
            message: message.into(),
        }
    }

    /// Rattache l'erreur à une fonctionnalité et un champ.
    pub fn at(mut self, feature: impl Into<String>, field: impl Into<String>) -> Self {
        self.feature = Some(feature.into());
        self.field = Some(field.into());
        self
    }
}
