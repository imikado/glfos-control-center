//! Lancement du helper factice ([`FakeExecutor`]) : enregistre les requêtes
//! et rejoue des événements et une issue scriptés.

use std::sync::Mutex;

use glfos_core::contract::{ExecutionOptions, ExecutionOutcome, PortError, PrivilegedExecutor};
use glfos_core::entity::{ApplyRequest, HelperExit};
use glfos_panel_api::{Event, EventSink, ResultStatus, SecretId};

use crate::calls::{lock, CallLog};

/// Une exécution reçue par [`FakeExecutor`]. Seuls les **identifiants** des
/// secrets sont gardés, jamais leur valeur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Execution {
    /// Requête transmise au helper.
    pub request: ApplyRequest,
    /// Identifiants des secrets transmis.
    pub secret_ids: Vec<SecretId>,
    /// Options (`--dry-run`).
    pub options: ExecutionOptions,
}

#[derive(Debug)]
struct Script {
    events: Vec<Event>,
    outcome: Result<ExecutionOutcome, PortError>,
}

/// [`PrivilegedExecutor`] factice. Par défaut : un événement `result`
/// `success` puis `Exited(Success)`.
#[derive(Debug)]
pub struct FakeExecutor {
    script: Mutex<Script>,
    calls: CallLog<Execution>,
}

impl Default for FakeExecutor {
    fn default() -> Self {
        FakeExecutor::succeeding()
    }
}

impl FakeExecutor {
    /// Le helper réussit.
    pub fn succeeding() -> Self {
        FakeExecutor::scripted(
            vec![Event::Result {
                status: ResultStatus::Success,
                reboot_required: false,
                reason: None,
                message: None,
            }],
            Ok(ExecutionOutcome::Exited(HelperExit::Success)),
        )
    }

    /// Le helper se termine avec `exit`, après un événement `result` cohérent.
    pub fn exiting(exit: HelperExit) -> Self {
        let status = match exit {
            HelperExit::Success => ResultStatus::Success,
            HelperExit::Failed | HelperExit::Internal => ResultStatus::Failure,
            _ => ResultStatus::Refused,
        };
        FakeExecutor::scripted(
            vec![Event::Result {
                status,
                reboot_required: false,
                reason: None,
                message: None,
            }],
            Ok(ExecutionOutcome::Exited(exit)),
        )
    }

    /// L'utilisateur annule l'authentification (pkexec 126/127).
    pub fn cancelled() -> Self {
        FakeExecutor::scripted(vec![], Ok(ExecutionOutcome::AuthenticationCancelled))
    }

    /// Événements et issue donnés.
    pub fn scripted(events: Vec<Event>, outcome: Result<ExecutionOutcome, PortError>) -> Self {
        FakeExecutor {
            script: Mutex::new(Script { events, outcome }),
            calls: CallLog::new(),
        }
    }

    /// Exécutions reçues.
    pub fn calls(&self) -> &CallLog<Execution> {
        &self.calls
    }
}

impl PrivilegedExecutor for FakeExecutor {
    fn execute(
        &self,
        request: &ApplyRequest,
        secrets: &[glfos_panel_api::Secret],
        options: ExecutionOptions,
        events: &mut dyn EventSink,
    ) -> Result<ExecutionOutcome, PortError> {
        self.calls.record(Execution {
            request: request.clone(),
            secret_ids: secrets.iter().map(|s| s.id().clone()).collect(),
            options,
        });
        let script = lock(&self.script);
        for event in &script.events {
            events.emit(event.clone());
        }
        script.outcome.clone()
    }
}

#[cfg(test)]
mod tests {
    use glfos_core::entity::{ApplyPlan, HelperCommand};
    use glfos_panel_api::secrecy::SecretString;
    use glfos_panel_api::{Secret, VecEventSink};

    use super::*;

    #[test]
    fn records_requests_without_secret_values() {
        let exec = FakeExecutor::succeeding();
        let request = ApplyRequest::new(HelperCommand::Apply, ApplyPlan::default());
        let secret = Secret::new(
            SecretId::new("demo:pin").unwrap(),
            SecretString::from("hunter2".to_owned()),
        );
        let mut sink = VecEventSink::default();
        let outcome = exec
            .execute(&request, &[secret], ExecutionOptions::default(), &mut sink)
            .unwrap();
        assert_eq!(outcome, ExecutionOutcome::Exited(HelperExit::Success));
        assert_eq!(sink.events.len(), 1);
        let calls = exec.calls().all();
        assert_eq!(calls[0].secret_ids[0].as_str(), "demo:pin");
        assert!(!format!("{calls:?}").contains("hunter2"));
    }

    #[test]
    fn scripted_outcomes() {
        let request = ApplyRequest::new(HelperCommand::Immediate, ApplyPlan::default());
        let mut sink = VecEventSink::default();
        let run = |e: FakeExecutor, sink: &mut VecEventSink| {
            e.execute(&request, &[], ExecutionOptions { dry_run: true }, sink)
        };
        assert_eq!(
            run(FakeExecutor::cancelled(), &mut sink).unwrap(),
            ExecutionOutcome::AuthenticationCancelled
        );
        assert_eq!(
            run(FakeExecutor::exiting(HelperExit::Conflict), &mut sink).unwrap(),
            ExecutionOutcome::Exited(HelperExit::Conflict)
        );
        assert!(matches!(
            sink.events.last(),
            Some(Event::Result {
                status: ResultStatus::Refused,
                ..
            })
        ));
    }
}
