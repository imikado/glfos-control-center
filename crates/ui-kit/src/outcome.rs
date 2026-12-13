//! Écran de fin d'une application : traduction du code de sortie du helper,
//! de son dernier événement `result` et des avertissements en un message
//! lisible (spec §5.5, §5.8 ; `docs/protocol/exit-codes.md`).
//!
//! Fonctions pures : testables sans affichage.

use gettextrs::gettext;
use glfos_core::contract::{ExecutionOutcome, PortError};
use glfos_core::entity::HelperExit;
use glfos_panel_api::{Event, RebuildMode, ResultStatus};

/// Résultat final tel que rapporté par l'événement `result` du helper.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResultReport {
    /// Statut, si un événement `result` a été reçu.
    pub status: Option<ResultStatus>,
    /// Redémarrage nécessaire.
    pub reboot_required: bool,
    /// Code stable de la raison.
    pub reason: Option<String>,
    /// Message en anglais, sans secret.
    pub message: Option<String>,
    /// Avertissements reçus (`warning`), messages en anglais.
    pub warnings: Vec<String>,
    /// Nombre d'actions en échec (`action_failed`) : les autres avertissements
    /// (`fallback_rebuild`…) sont informatifs et ne changent pas l'écran de fin.
    pub failed_actions: usize,
}

impl ResultReport {
    /// Retient ce qui sert à l'écran de fin : avertissements et dernier
    /// événement `result` (toujours le dernier émis, `docs/protocol/events.md`).
    pub fn record(&mut self, event: &Event) {
        match event {
            Event::Warning { code, message, .. } => {
                if code != "dry_run" {
                    self.warnings.push(message.clone());
                    if code == "action_failed" {
                        self.failed_actions += 1;
                    }
                }
            }
            Event::Result {
                status,
                reboot_required,
                reason,
                message,
            } => {
                self.status = Some(*status);
                self.reboot_required = *reboot_required;
                self.reason = reason.clone();
                self.message = message.clone();
            }
            Event::Step { .. } | Event::Log { .. } | Event::Waiting { .. } => {}
        }
    }
}

/// Nature de l'écran de fin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndKind {
    /// Tout est appliqué.
    Success,
    /// Appliqué, avec des avertissements ciblés (action après reconstruction, §5.8).
    SuccessWithWarnings,
    /// Échec ou refus : les modifications restent en attente.
    Failure,
    /// Authentification annulée : aucun message, retour silencieux (§5.5).
    Cancelled,
}

/// Ce que l'interface doit afficher et faire à la fin d'une application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyEnd {
    /// Nature.
    pub kind: EndKind,
    /// Titre, traduit.
    pub title: String,
    /// Message, traduit.
    pub message: String,
    /// Détail technique (message du helper, code), pour « Copier le rapport ».
    pub detail: Option<String>,
    /// Proposer « Redémarrer maintenant » / « Plus tard » (mode `boot`, §5.4).
    pub offer_reboot: bool,
    /// Recharger tous les panneaux (après un succès, §3.3 point 6).
    pub reload_all: bool,
    /// Proposer de recharger les panneaux (fichier modifié entre-temps, §5.8).
    pub offer_reload: bool,
    /// Proposer de relancer l'application (glf-update code 76).
    pub offer_retry: bool,
}

impl ApplyEnd {
    fn failure(title: String, message: String, detail: Option<String>) -> Self {
        ApplyEnd {
            kind: EndKind::Failure,
            title,
            message,
            detail,
            offer_reboot: false,
            reload_all: false,
            offer_reload: false,
            offer_retry: false,
        }
    }

    /// Vrai si les modifications en attente doivent être gardées.
    pub fn keeps_pending_changes(&self) -> bool {
        matches!(self.kind, EndKind::Failure | EndKind::Cancelled)
    }
}

fn kept() -> String {
    gettext("Your changes are kept: you can fix them and apply again.")
}

fn detail_of(report: &ResultReport, code: Option<i32>) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(code) = code {
        parts.push(format!("exit code: {code}"));
    }
    if let Some(reason) = &report.reason {
        parts.push(format!("reason: {reason}"));
    }
    if let Some(message) = &report.message {
        parts.push(format!("message: {message}"));
    }
    for warning in &report.warnings {
        parts.push(format!("warning: {warning}"));
    }
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// Interprète la fin d'une exécution du helper.
///
/// `rebuild` est le mode du plan envoyé : le redémarrage est proposé si le
/// helper le demande (`reboot_required`) ou si le plan était en `boot`.
pub fn interpret(
    outcome: &Result<ExecutionOutcome, PortError>,
    report: &ResultReport,
    rebuild: RebuildMode,
) -> ApplyEnd {
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            return ApplyEnd::failure(
                gettext("The changes could not be applied"),
                format!(
                    "{} {}",
                    gettext("The privileged helper could not be started."),
                    kept()
                ),
                Some(error.to_string()),
            )
        }
    };
    let exit = match outcome {
        ExecutionOutcome::AuthenticationCancelled => {
            return ApplyEnd {
                kind: EndKind::Cancelled,
                title: String::new(),
                message: String::new(),
                detail: None,
                offer_reboot: false,
                reload_all: false,
                offer_reload: false,
                offer_retry: false,
            }
        }
        ExecutionOutcome::Abnormal(what) => {
            let mut detail = detail_of(report, None).unwrap_or_default();
            if !detail.is_empty() {
                detail.push('\n');
            }
            detail.push_str(what);
            return ApplyEnd::failure(
                gettext("The application ended unexpectedly"),
                format!(
                    "{} {}",
                    gettext("The privileged helper stopped abnormally. Check the result of the last application when the window is reopened."),
                    kept()
                ),
                Some(detail),
            );
        }
        ExecutionOutcome::Exited(exit) => *exit,
    };
    let detail = detail_of(report, Some(exit.code()));
    match exit {
        HelperExit::Success => {
            let offer_reboot = report.reboot_required || rebuild == RebuildMode::Boot;
            let with_warnings = report.failed_actions > 0;
            let message = match (offer_reboot, with_warnings) {
                (true, false) => gettext(
                    "The changes have been applied. Restart the computer to use the new configuration.",
                ),
                (false, false) => gettext("The changes have been applied."),
                (true, true) => gettext(
                    "The configuration has been applied, but some actions failed. Restart the computer to use the new configuration, then retry the failed actions.",
                ),
                (false, true) => gettext(
                    "The configuration has been applied, but some actions failed. They can be retried on their own.",
                ),
            };
            ApplyEnd {
                kind: if with_warnings {
                    EndKind::SuccessWithWarnings
                } else {
                    EndKind::Success
                },
                title: gettext("Changes applied"),
                message,
                detail,
                offer_reboot,
                reload_all: true,
                offer_reload: false,
                offer_retry: false,
            }
        }
        HelperExit::Failed => {
            let message = match report.reason.as_deref() {
                Some("staging_refused") => gettext(
                    "GLF OS update refused the prepared files. This is an internal error of the Control Center; please report it.",
                ),
                Some("network_offline" | "network-offline") => gettext(
                    "No Internet connection: the system update could not download what it needed.",
                ),
                _ => gettext(
                    "The system rebuild failed. The previous configuration has been restored.",
                ),
            };
            ApplyEnd::failure(
                gettext("The changes could not be applied"),
                format!("{message} {}", kept()),
                detail,
            )
        }
        HelperExit::Refused => {
            let message = match report.reason.as_deref() {
                Some("pre_evaluation_failed") => gettext(
                    "The new configuration does not evaluate. Nothing was changed on the system.",
                ),
                Some("action_refused") => gettext(
                    "A requested action was refused. Nothing was changed on the system.",
                ),
                Some("not_allowed") => gettext(
                    "A file outside the allowed list was requested. Nothing was changed on the system.",
                ),
                _ => gettext("The changes were refused. Nothing was changed on the system."),
            };
            ApplyEnd::failure(
                gettext("The changes could not be applied"),
                format!("{message} {}", kept()),
                detail,
            )
        }
        HelperExit::Conflict => ApplyEnd {
            offer_reload: true,
            ..ApplyEnd::failure(
                gettext("Files changed in the meantime"),
                format!(
                    "{} {}",
                    gettext("A configuration file was modified since it was read (by hand, by another tool or by an update). Nothing was written. Reload the panels to see the current state."),
                    kept()
                ),
                detail,
            )
        },
        HelperExit::ProtocolMismatch => ApplyEnd::failure(
            gettext("Inconsistent installation"),
            gettext("The Control Center and its privileged helper come from different versions. Restart the computer after an update, or reinstall the Control Center."),
            detail,
        ),
        HelperExit::Busy => ApplyEnd::failure(
            gettext("An application is already running"),
            format!(
                "{} {}",
                gettext("Another application of changes is in progress. Wait for it to finish."),
                kept()
            ),
            detail,
        ),
        HelperExit::RetryNeeded => ApplyEnd {
            offer_retry: true,
            ..ApplyEnd::failure(
                gettext("Please apply again"),
                format!(
                    "{} {}",
                    gettext("GLF OS update resumed an interrupted installation. Apply the changes again."),
                    kept()
                ),
                detail,
            )
        },
        HelperExit::WaitTimeout => ApplyEnd::failure(
            gettext("The system update is taking too long"),
            format!(
                "{} {}",
                gettext("A GLF OS update has been running for more than 2 hours. Nothing was written."),
                kept()
            ),
            detail,
        ),
        HelperExit::RecoveryNeeded => ApplyEnd::failure(
            gettext("A previous application was interrupted"),
            format!(
                "{} {}",
                gettext("Finish or restore the interrupted application before applying new changes."),
                kept()
            ),
            detail,
        ),
        HelperExit::Internal | HelperExit::Usage => ApplyEnd::failure(
            gettext("Internal error"),
            format!(
                "{} {}",
                gettext("The privileged helper reported an internal error. Please copy the report and send it to the GLF OS team."),
                kept()
            ),
            detail,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exited(exit: HelperExit) -> Result<ExecutionOutcome, PortError> {
        Ok(ExecutionOutcome::Exited(exit))
    }

    #[test]
    fn cancelled_is_silent() {
        let end = interpret(
            &Ok(ExecutionOutcome::AuthenticationCancelled),
            &ResultReport::default(),
            RebuildMode::Switch,
        );
        assert_eq!(end.kind, EndKind::Cancelled);
        assert!(end.title.is_empty() && end.message.is_empty());
        assert!(end.keeps_pending_changes());
        assert!(!end.reload_all);
    }

    #[test]
    fn success_reloads_and_offers_reboot_in_boot_mode() {
        let report = ResultReport {
            status: Some(ResultStatus::Success),
            ..ResultReport::default()
        };
        let end = interpret(&exited(HelperExit::Success), &report, RebuildMode::Boot);
        assert_eq!(end.kind, EndKind::Success);
        assert!(end.offer_reboot && end.reload_all);
        assert!(!end.keeps_pending_changes());
        let end = interpret(&exited(HelperExit::Success), &report, RebuildMode::Switch);
        assert!(!end.offer_reboot);
        let rebooting = ResultReport {
            reboot_required: true,
            ..report
        };
        let end = interpret(
            &exited(HelperExit::Success),
            &rebooting,
            RebuildMode::Switch,
        );
        assert!(end.offer_reboot);
    }

    #[test]
    fn warnings_are_reported() {
        let report = ResultReport {
            warnings: vec!["samba password not set".into()],
            failed_actions: 1,
            ..ResultReport::default()
        };
        let end = interpret(&exited(HelperExit::Success), &report, RebuildMode::Switch);
        assert_eq!(end.kind, EndKind::SuccessWithWarnings);
        assert!(end.detail.unwrap().contains("samba password"));
    }

    #[test]
    fn informative_warnings_are_not_failures() {
        let mut report = ResultReport::default();
        report.record(&Event::Warning {
            code: "fallback_rebuild".into(),
            message: "customized.nix is missing: rebuilding with nixos-rebuild".into(),
            panel: None,
        });
        let end = interpret(&exited(HelperExit::Success), &report, RebuildMode::Switch);
        assert_eq!(end.kind, EndKind::Success);
        assert_eq!(end.message, "The changes have been applied.");
        assert!(end.detail.unwrap().contains("nixos-rebuild"));
    }

    #[test]
    fn every_failure_keeps_changes() {
        for exit in [
            HelperExit::Failed,
            HelperExit::Refused,
            HelperExit::Conflict,
            HelperExit::ProtocolMismatch,
            HelperExit::Busy,
            HelperExit::RetryNeeded,
            HelperExit::WaitTimeout,
            HelperExit::RecoveryNeeded,
            HelperExit::Internal,
            HelperExit::Usage,
        ] {
            let end = interpret(&exited(exit), &ResultReport::default(), RebuildMode::Switch);
            assert_eq!(end.kind, EndKind::Failure, "{exit:?}");
            assert!(end.keeps_pending_changes());
            assert!(!end.reload_all);
            assert!(!end.title.is_empty() && !end.message.is_empty());
            assert!(end
                .detail
                .unwrap()
                .contains(&format!("exit code: {}", exit.code())));
        }
        let conflict = interpret(
            &exited(HelperExit::Conflict),
            &ResultReport::default(),
            RebuildMode::Switch,
        );
        assert!(conflict.offer_reload);
        let retry = interpret(
            &exited(HelperExit::RetryNeeded),
            &ResultReport::default(),
            RebuildMode::Switch,
        );
        assert!(retry.offer_retry);
    }

    #[test]
    fn abnormal_end_and_port_error() {
        let end = interpret(
            &Ok(ExecutionOutcome::Abnormal("killed by signal 9".into())),
            &ResultReport::default(),
            RebuildMode::Switch,
        );
        assert_eq!(end.kind, EndKind::Failure);
        assert!(end.detail.unwrap().contains("signal 9"));
        let end = interpret(
            &Err(PortError::Unavailable("pkexec".into())),
            &ResultReport::default(),
            RebuildMode::Switch,
        );
        assert_eq!(end.kind, EndKind::Failure);
        assert!(end.detail.unwrap().contains("pkexec"));
    }

    #[test]
    fn report_records_warnings_and_result() {
        let mut report = ResultReport::default();
        report.record(&Event::Warning {
            code: "dry_run".into(),
            message: "nothing written".into(),
            panel: None,
        });
        report.record(&Event::Warning {
            code: "action_failed".into(),
            message: "marker failed".into(),
            panel: Some("demo".into()),
        });
        report.record(&Event::Result {
            status: ResultStatus::Success,
            reboot_required: true,
            reason: Some("boot_mode".into()),
            message: None,
        });
        assert_eq!(report.warnings, vec!["marker failed".to_owned()]);
        assert_eq!(report.status, Some(ResultStatus::Success));
        assert!(report.reboot_required);
    }

    #[test]
    fn reason_specific_messages() {
        let report = ResultReport {
            reason: Some("pre_evaluation_failed".into()),
            message: Some("error: undefined variable 'x'".into()),
            ..ResultReport::default()
        };
        let end = interpret(&exited(HelperExit::Refused), &report, RebuildMode::Switch);
        assert!(end.message.contains("does not evaluate"));
        assert!(end.detail.unwrap().contains("undefined variable"));
    }
}
