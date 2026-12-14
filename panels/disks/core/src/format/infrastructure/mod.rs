//! Adaptateurs du port `DiskFormatter` : le helper (action immédiate
//! `FormatDisk`, §5.6) et la démonstration, qui ne formate rien.

use std::sync::{Arc, Mutex};

use glfos_core::contract::{ExecutionOptions, ExecutionOutcome, PrivilegedExecutor};
use glfos_core::entity::{ApplyPlan, ApplyRequest, HelperCommand, HelperExit, PanelPlan};
use glfos_panel_api::{Event, EventSink, RebuildMode, VecEventSink};

use super::domain::{DiskFormatter, FormatError, FormatRequest};
use crate::privileged::DisksAction;
use crate::DESCRIPTOR;

/// Requête du helper (sous-commande `immediate`, §5.6) pour une action.
pub fn immediate_request(action: &DisksAction) -> ApplyRequest {
    ApplyRequest::new(
        HelperCommand::Immediate,
        ApplyPlan {
            rebuild: RebuildMode::None,
            wiring: vec![],
            panels: vec![PanelPlan {
                panel: DESCRIPTOR.id.to_owned(),
                data_version: DESCRIPTOR.data_version,
                files: vec![],
                actions: vec![action.to_value()],
            }],
            secrets: vec![],
        },
    )
}

/// Message du dernier événement `result` du helper.
fn result_message(events: &VecEventSink) -> Option<String> {
    events.events.iter().rev().find_map(|event| match event {
        Event::Result { message, .. } => message.clone(),
        _ => None,
    })
}

/// Formatage par le helper (`pkexec`), revérifié en root.
pub struct HelperFormatter {
    executor: Arc<dyn PrivilegedExecutor>,
    dry_run: bool,
}

impl HelperFormatter {
    /// Adaptateur lançant le helper par `executor` (`dry_run` : option
    /// globale `--dry-run`, le helper ne touche à rien).
    pub fn new(executor: Arc<dyn PrivilegedExecutor>, dry_run: bool) -> Self {
        HelperFormatter { executor, dry_run }
    }
}

impl DiskFormatter for HelperFormatter {
    fn format(&self, request: &FormatRequest) -> Result<(), FormatError> {
        let mut events = VecEventSink::default();
        let outcome = self
            .executor
            .execute(
                &immediate_request(&DisksAction::format(request)),
                &[],
                ExecutionOptions {
                    dry_run: self.dry_run,
                },
                &mut events as &mut dyn EventSink,
            )
            .map_err(|e| FormatError::Failed(e.to_string()))?;
        match outcome {
            ExecutionOutcome::Exited(HelperExit::Success) => Ok(()),
            ExecutionOutcome::AuthenticationCancelled => Err(FormatError::Cancelled),
            ExecutionOutcome::Exited(exit) => Err(FormatError::Failed(
                result_message(&events).unwrap_or_else(|| format!("helper exited with {exit:?}")),
            )),
            ExecutionOutcome::Abnormal(reason) => Err(FormatError::Failed(reason)),
        }
    }
}

/// Mode `--demo` : rien n'est formaté, les demandes sont gardées.
#[derive(Debug, Default)]
pub struct DemoFormatter {
    requests: Mutex<Vec<FormatRequest>>,
}

impl DemoFormatter {
    /// Demandes reçues, dans l'ordre.
    pub fn requests(&self) -> Vec<FormatRequest> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl DiskFormatter for DemoFormatter {
    fn format(&self, request: &FormatRequest) -> Result<(), FormatError> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(request.clone());
        Ok(())
    }
}
