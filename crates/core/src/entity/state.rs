//! Fichiers d'état écrits par le helper dans `/var/lib/glfos-control-center/`
//! (spec §5.8) : [`LastApply`] (`last-apply.json`) et [`Journal`]
//! (`journal.json`). Le helper les écrit, l'interface les lit. Formats :
//! `docs/protocol/state.md`. Aucun ne contient de secret ni de contenu de
//! fichier : seulement des chemins et des métadonnées.

use std::path::PathBuf;

use glfos_panel_api::{NixosPath, RebuildMode, ResultStatus};
use serde::{Deserialize, Serialize};

/// Version du format de `last-apply.json`.
pub const LAST_APPLY_VERSION: u32 = 1;
/// Version du format de `journal.json` (et de `backups/<id>/manifest.json`).
pub const JOURNAL_VERSION: u32 = 1;

/// Avertissement émis pendant l'exécution (repris dans `last-apply.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarningRecord {
    /// Code stable (`docs/protocol/events.md`).
    pub code: String,
    /// Message.
    pub message: String,
    /// Panneau concerné.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
}

/// `last-apply.json` : issue de la dernière exécution du helper (hors
/// `--dry-run`), lue par l'interface au lancement suivant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LastApply {
    /// [`LAST_APPLY_VERSION`].
    pub version: u32,
    /// Sous-commande : `apply`, `immediate`, `recover restore`, `recover finish`.
    pub command: String,
    /// Fin de l'exécution, en secondes Unix.
    pub finished: u64,
    /// Issue.
    pub status: ResultStatus,
    /// Redémarrage nécessaire (mode `boot`).
    pub reboot_required: bool,
    /// Code stable de l'événement `result`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Message de l'événement `result`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Code de sortie du helper (`HelperExit`).
    pub exit_code: i32,
    /// Panneaux du plan.
    pub panels: Vec<String>,
    /// Avertissements émis.
    pub warnings: Vec<WarningRecord>,
}

/// État de la transaction enregistré dans le journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalState {
    /// Écriture en cours : les fichiers sont peut-être à moitié écrits.
    Writing,
    /// Fichiers écrits, reconstruction lancée ou à lancer.
    Written,
}

/// Fichier de la transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalFile {
    /// Chemin relatif à `/etc/nixos`.
    pub path: NixosPath,
    /// Le fichier existait avant (copie dans le dossier de sauvegarde).
    pub existed: bool,
    /// Ses droits d'origine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
    /// Nom de la copie dans le dossier de sauvegarde.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
}

/// Droits d'origine d'un dossier rendu temporairement inscriptible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirMode {
    /// Dossier (chemin réel).
    pub path: PathBuf,
    /// Droits d'origine.
    pub mode: u32,
}

/// Journal du helper (`journal.json`, aussi `backups/<id>/manifest.json`).
/// Présent tant qu'une application n'est pas validée ; son existence au
/// lancement suivant signale une application interrompue (§5.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    /// [`JOURNAL_VERSION`].
    pub version: u32,
    /// Identifiant de l'application (aussi nom du dossier de sauvegarde).
    pub id: String,
    /// État.
    pub state: JournalState,
    /// Début (secondes Unix).
    pub started: u64,
    /// Mode de reconstruction demandé.
    pub rebuild: RebuildMode,
    /// Repli `nixos-rebuild` (fichiers de glf-update compris dans la transaction).
    pub fallback: bool,
    /// Panneaux du plan.
    pub panels: Vec<String>,
    /// Génération active au début (`/run/current-system`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_before: Option<PathBuf>,
    /// Dossier de sauvegarde.
    pub backup_dir: PathBuf,
    /// Fichiers touchés.
    pub files: Vec<JournalFile>,
    /// Dossiers créés (à retirer en cas de restauration), du plus haut au plus profond.
    pub created_dirs: Vec<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! example {
        ($name:literal) => {
            include_str!(concat!("../../../../docs/protocol/examples/", $name))
        };
    }

    #[test]
    fn documented_last_apply_examples() {
        let last: LastApply = serde_json::from_str(example!("last-apply-valid.json")).unwrap();
        assert_eq!(last.version, LAST_APPLY_VERSION);
        assert_eq!(last.status, ResultStatus::Success);
        assert_eq!(last.warnings[0].code, "action_failed");
        // Aller-retour : le format est stable.
        let again: LastApply =
            serde_json::from_str(&serde_json::to_string(&last).unwrap()).unwrap();
        assert_eq!(again, last);
        // `finished_at` (ancien nom) et les champs inconnus sont refusés.
        assert!(serde_json::from_str::<LastApply>(example!("last-apply-invalid.json")).is_err());
    }

    #[test]
    fn documented_journal_examples() {
        let journal: Journal = serde_json::from_str(example!("journal-valid.json")).unwrap();
        assert_eq!(journal.version, JOURNAL_VERSION);
        assert_eq!(journal.state, JournalState::Written);
        assert_eq!(journal.files.len(), 2);
        let again: Journal =
            serde_json::from_str(&serde_json::to_string(&journal).unwrap()).unwrap();
        assert_eq!(again, journal);
        assert!(serde_json::from_str::<Journal>(example!("journal-invalid.json")).is_err());
    }
}
