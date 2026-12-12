//! Contribution d'un panneau au plan d'application (spec §4.4, §5.4).

use serde::{Deserialize, Serialize};

use crate::fingerprint::ExpectedFile;
use crate::path::NixosPath;
use crate::secret::Secret;

/// Mode de reconstruction minimal requis (spec §5.4).
///
/// Ordre total `None < Switch < Boot` : le plan retient le plus fort
/// ([`RebuildMode::max`] de `Ord`).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RebuildMode {
    /// Aucune reconstruction (réglage immédiat, action seule).
    #[default]
    None,
    /// `glf-update --apply-config --switch` : activation immédiate.
    Switch,
    /// Défaut de glf-update : nouvelle génération au prochain démarrage
    /// (bureau, canal, partages Samba…). L'écran de fin propose de redémarrer.
    Boot,
}

/// Opération sur un fichier de `/etc/nixos` (spec §4.4).
///
/// Chaque opération porte l'état attendu du fichier **tel qu'il a été lu**
/// ([`ExpectedFile`]) : si le fichier a changé entre la lecture et
/// l'application, le helper refuse tout le plan sans rien écrire (§5.8).
///
/// Forme JSON : objet étiqueté par `"op"` (voir `docs/protocol/plan.md`).
/// Le helper revalide chaque chemin contre sa liste blanche (§5.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum FileOp {
    /// Écriture complète d'un fichier géré (`customConfig/GLF-Apps/<id>/…`,
    /// limité à `descriptor.managed_files`).
    Write {
        /// Fichier visé.
        path: NixosPath,
        /// Contenu complet (texte UTF-8 : Nix ou JSON).
        content: String,
        /// État attendu avant écriture.
        expected: ExpectedFile,
    },
    /// Suppression d'un fichier (anciens fichiers migrés, §4.6).
    Delete {
        /// Fichier visé.
        path: NixosPath,
        /// État attendu avant suppression.
        expected: ExpectedFile,
    },
    /// Réécriture d'une région balisée d'un fichier non géré (`customized.nix`,
    /// `flake.nix`), le reste du fichier étant conservé à l'octet près (§4.5).
    EditRegion {
        /// Fichier visé.
        path: NixosPath,
        /// Nom de la région (ex. `glf-customizer managed`).
        region: String,
        /// Nouveau contenu de la région, sans les marqueurs.
        content: String,
        /// État attendu avant écriture.
        expected: ExpectedFile,
    },
    /// Ajout idempotent d'un import (ex. `./GLF-Apps` dans
    /// `customConfig/default.nix`, §4.6).
    AddImport {
        /// Fichier visé.
        path: NixosPath,
        /// Import à ajouter, tel qu'écrit en Nix (ex. `./GLF-Apps`).
        import: String,
        /// État attendu avant écriture.
        expected: ExpectedFile,
    },
    /// Retrait d'un import connu (migration, §4.6).
    RemoveImport {
        /// Fichier visé.
        path: NixosPath,
        /// Import à retirer (ex. `./firewall.nix`).
        import: String,
        /// État attendu avant écriture.
        expected: ExpectedFile,
    },
    /// Retrait d'un bloc connu (ex. `fileSystems."/data"` de
    /// `hardware-configuration.nix`, migration des disques, §4.6).
    RemoveBlock {
        /// Fichier visé.
        path: NixosPath,
        /// Bloc à retirer, désigné par son chemin d'attribut Nix
        /// (ex. `fileSystems."/data"`).
        block: String,
        /// État attendu avant écriture.
        expected: ExpectedFile,
    },
}

impl FileOp {
    /// Fichier visé par l'opération.
    pub fn path(&self) -> &NixosPath {
        match self {
            FileOp::Write { path, .. }
            | FileOp::Delete { path, .. }
            | FileOp::EditRegion { path, .. }
            | FileOp::AddImport { path, .. }
            | FileOp::RemoveImport { path, .. }
            | FileOp::RemoveBlock { path, .. } => path,
        }
    }

    /// État attendu du fichier avant l'opération.
    pub fn expected(&self) -> &ExpectedFile {
        match self {
            FileOp::Write { expected, .. }
            | FileOp::Delete { expected, .. }
            | FileOp::EditRegion { expected, .. }
            | FileOp::AddImport { expected, .. }
            | FileOp::RemoveImport { expected, .. }
            | FileOp::RemoveBlock { expected, .. } => expected,
        }
    }

    /// Nom de l'opération, tel qu'en JSON (`write`, `delete`…).
    pub fn kind(&self) -> &'static str {
        match self {
            FileOp::Write { .. } => "write",
            FileOp::Delete { .. } => "delete",
            FileOp::EditRegion { .. } => "edit_region",
            FileOp::AddImport { .. } => "add_import",
            FileOp::RemoveImport { .. } => "remove_import",
            FileOp::RemoveBlock { .. } => "remove_block",
        }
    }
}

/// Ce qu'un panneau demande d'appliquer (spec §4.4).
///
/// Produite par [`PanelBackend::contribution`](crate::PanelBackend::contribution),
/// fusionnée avec celles des autres panneaux dans l'`ApplyPlan` de `glfos-core`.
///
/// Un panneau à réglages immédiats (Processeur) ne renvoie jamais de
/// contribution en attente (§4.3).
#[derive(Debug, Clone, Default)]
pub struct Contribution {
    /// Opérations sur fichiers ; chaque `Write` vise un fichier de
    /// `descriptor.managed_files` (ou une région, ou une migration).
    pub files: Vec<FileOp>,
    /// Actions root du panneau, sérialisées par le panneau lui-même ; le helper
    /// les confie au [`PrivilegedHandler`](crate::PrivilegedHandler) du même
    /// panneau, qui les revalide (§4.4).
    pub actions: Vec<serde_json::Value>,
    /// Mode de reconstruction minimal requis.
    pub rebuild: RebuildMode,
    /// Secrets référencés par les actions (par leur [`SecretId`](crate::SecretId)).
    /// Jamais sérialisés dans le plan : ils suivent le plan sur l'entrée
    /// standard du helper (§5.2, `docs/protocol/secrets.md`).
    pub secrets: Vec<Secret>,
}

impl Contribution {
    /// Contribution vide (rien à appliquer).
    pub fn empty() -> Self {
        Contribution::default()
    }

    /// Vrai si la contribution ne demande rien.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.actions.is_empty() && self.rebuild == RebuildMode::None
    }
}

/// Égalité sans comparer la valeur des secrets (seulement leurs identifiants),
/// pour vérifier qu'une sortie est déterministe sans manipuler de secret.
impl PartialEq for Contribution {
    fn eq(&self, other: &Self) -> bool {
        self.files == other.files
            && self.actions == other.actions
            && self.rebuild == other.rebuild
            && self
                .secrets
                .iter()
                .map(Secret::id)
                .eq(other.secrets.iter().map(Secret::id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuild_mode_order() {
        assert!(RebuildMode::None < RebuildMode::Switch);
        assert!(RebuildMode::Switch < RebuildMode::Boot);
        let strongest = [RebuildMode::Switch, RebuildMode::Boot, RebuildMode::None]
            .into_iter()
            .max();
        assert_eq!(strongest, Some(RebuildMode::Boot));
        assert_eq!(
            serde_json::to_string(&RebuildMode::Switch).unwrap(),
            "\"switch\""
        );
    }

    #[test]
    fn file_op_json_round_trip() {
        let op = FileOp::Write {
            path: NixosPath::new("customConfig/GLF-Apps/demo/demo.nix").unwrap(),
            content: "{ }\n".into(),
            expected: ExpectedFile::Absent,
        };
        let json = serde_json::to_value(&op).unwrap();
        assert_eq!(json["op"], "write");
        assert_eq!(json["expected"], "absent");
        let back: FileOp = serde_json::from_value(json).unwrap();
        assert_eq!(back, op);
        assert_eq!(back.kind(), "write");
    }

    #[test]
    fn file_op_rejects_unknown_fields_and_bad_paths() {
        let extra = serde_json::json!({
            "op": "delete", "path": "a.nix", "expected": "absent", "mode": 777
        });
        assert!(serde_json::from_value::<FileOp>(extra).is_err());
        let bad =
            serde_json::json!({ "op": "delete", "path": "/etc/shadow", "expected": "absent" });
        assert!(serde_json::from_value::<FileOp>(bad).is_err());
    }

    #[test]
    fn empty_contribution() {
        assert!(Contribution::empty().is_empty());
        let c = Contribution {
            rebuild: RebuildMode::Switch,
            ..Contribution::default()
        };
        assert!(!c.is_empty());
    }
}
