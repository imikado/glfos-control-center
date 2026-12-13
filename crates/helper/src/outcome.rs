//! Issue d'une exécution : code de sortie et événement `result` (spec §5.3,
//! `docs/protocol/events.md`, `docs/protocol/exit-codes.md`), et relais des
//! événements vers journald.

use glfos_core::entity::HelperExit;
use glfos_panel_api::{Event, EventSink, LogStream, ResultStatus};
use serde::Serialize;

use crate::host::Host;

/// Codes stables de `result.reason` (`docs/protocol/events.md`).
pub mod reason {
    /// Succès en mode `boot` : redémarrage nécessaire.
    pub const BOOT_MODE: &str = "boot_mode";
    /// Plan mal formé ou incohérent.
    pub const INVALID_PLAN: &str = "invalid_plan";
    /// Opération hors liste blanche.
    pub const NOT_ALLOWED: &str = "not_allowed";
    /// Action refusée par le handler de son panneau.
    pub const ACTION_REFUSED: &str = "action_refused";
    /// Empreinte périmée : fichier modifié depuis sa lecture.
    pub const STALE_FILE: &str = "stale_file";
    /// Versions d'interface et de helper incompatibles.
    pub const PROTOCOL_MISMATCH: &str = "protocol_mismatch";
    /// Une autre application est en cours.
    pub const BUSY: &str = "busy";
    /// Pré-évaluation en échec.
    pub const PRE_EVALUATION_FAILED: &str = "pre_evaluation_failed";
    /// Reconstruction en échec (glf-update `1`, nixos-rebuild, écriture…).
    pub const REBUILD_FAILED: &str = "rebuild_failed";
    /// Dossier préparé refusé par glf-update (code `2`).
    pub const STAGING_REFUSED: &str = "staging_refused";
    /// glf-update a repris une installation interrompue (code `76`).
    pub const RETRY_NEEDED: &str = "retry_needed";
    /// glf-update toujours en cours après 2 h.
    pub const WAIT_TIMEOUT: &str = "wait_timeout";
    /// Application précédente interrompue.
    pub const RECOVERY_NEEDED: &str = "recovery_needed";
    /// Erreur interne.
    pub const INTERNAL_ERROR: &str = "internal_error";
    /// Action immédiate en échec (ajout d'IMPL-03).
    pub const ACTION_FAILED: &str = "action_failed";
}

/// Codes stables de `warning.code`.
pub mod warning {
    /// Action après reconstruction en échec (§5.8).
    pub const ACTION_FAILED: &str = "action_failed";
    /// Repli `nixos-rebuild` (§5.5).
    pub const FALLBACK_REBUILD: &str = "fallback_rebuild";
    /// Mode `--dry-run`.
    pub const DRY_RUN: &str = "dry_run";
}

/// Issue d'une exécution du helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Code de sortie.
    pub exit: HelperExit,
    /// Statut de l'événement `result`.
    pub status: ResultStatus,
    /// Redémarrage nécessaire.
    pub reboot_required: bool,
    /// Code stable de la raison.
    pub reason: Option<&'static str>,
    /// Message en anglais, sans secret.
    pub message: Option<String>,
}

impl Outcome {
    /// Succès.
    pub fn success(reboot_required: bool) -> Self {
        Outcome {
            exit: HelperExit::Success,
            status: ResultStatus::Success,
            reboot_required,
            reason: reboot_required.then_some(reason::BOOT_MODE),
            message: None,
        }
    }

    /// Refus avant toute écriture.
    pub fn refused(exit: HelperExit, reason: &'static str, message: impl Into<String>) -> Self {
        Outcome {
            exit,
            status: ResultStatus::Refused,
            reboot_required: false,
            reason: Some(reason),
            message: Some(message.into()),
        }
    }

    /// Échec après le début des écritures (fichiers restaurés).
    pub fn failure(exit: HelperExit, reason: &'static str, message: impl Into<String>) -> Self {
        Outcome {
            exit,
            status: ResultStatus::Failure,
            reboot_required: false,
            reason: Some(reason),
            message: Some(message.into()),
        }
    }

    /// Erreur interne.
    pub fn internal(message: impl Into<String>) -> Self {
        Outcome::failure(HelperExit::Internal, reason::INTERNAL_ERROR, message)
    }

    /// Événement `result` correspondant.
    pub fn event(&self) -> Event {
        Event::Result {
            status: self.status,
            reboot_required: self.reboot_required,
            reason: self.reason.map(str::to_owned),
            message: self.message.clone(),
        }
    }
}

/// Avertissement émis pendant l'exécution (repris dans `last-apply.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WarningRecord {
    /// Code stable.
    pub code: String,
    /// Message.
    pub message: String,
    /// Panneau concerné.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
}

/// Relaie les événements vers la sortie (`sink`) et journald, et garde les
/// avertissements pour `last-apply.json`.
pub struct Reporter<'a> {
    sink: &'a mut dyn EventSink,
    host: &'a dyn Host,
    /// Avertissements émis.
    pub warnings: Vec<WarningRecord>,
}

impl<'a> Reporter<'a> {
    /// Nouveau relais.
    pub fn new(sink: &'a mut dyn EventSink, host: &'a dyn Host) -> Self {
        Reporter {
            sink,
            host,
            warnings: Vec::new(),
        }
    }
}

impl EventSink for Reporter<'_> {
    fn emit(&mut self, event: Event) {
        // Priorités syslog : 3 erreur, 4 avertissement, 5 notice, 6 info.
        let (priority, line) = match &event {
            Event::Step { label, .. } => (6, format!("step: {label}")),
            Event::Log { stream, line } => (
                6,
                match stream {
                    LogStream::Helper => line.clone(),
                    LogStream::Stdout => format!("| {line}"),
                    LogStream::Stderr => format!("! {line}"),
                },
            ),
            Event::Waiting { reason, .. } => (5, format!("waiting: {reason:?}")),
            Event::Warning {
                code,
                message,
                panel,
            } => {
                self.warnings.push(WarningRecord {
                    code: code.clone(),
                    message: message.clone(),
                    panel: panel.clone(),
                });
                (4, format!("warning [{code}]: {message}"))
            }
            Event::Result {
                status,
                reason,
                message,
                ..
            } => (
                if *status == ResultStatus::Success {
                    5
                } else {
                    3
                },
                format!(
                    "result: {status:?} {} {}",
                    reason.as_deref().unwrap_or(""),
                    message.as_deref().unwrap_or("")
                ),
            ),
        };
        self.host.journal(priority, &line);
        self.sink.emit(event);
    }
}
