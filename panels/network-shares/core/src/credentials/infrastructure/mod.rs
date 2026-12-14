//! Infrastructure de la fonctionnalité `credentials` : écriture par le
//! helper (action immédiate `WriteCredentialsFile`, mot de passe par le
//! magasin de secrets), doublure mémoire du mode `--demo`, liste des
//! fichiers existants.

use std::path::Path;
use std::sync::{Arc, Mutex};

use glfos_core::contract::{ExecutionOptions, ExecutionOutcome, FileSystem, PrivilegedExecutor};
use glfos_core::entity::{ApplyPlan, ApplyRequest, HelperCommand, HelperExit, PanelPlan};
use glfos_panel_api::{Event, EventSink, RebuildMode, Secret, VecEventSink};
use secrecy::{ExposeSecret, SecretString};

use super::domain::{CredentialsError, CredentialsRequest, CredentialsStore};
use crate::privileged::SambaAction;
use crate::DESCRIPTOR;

/// Requête `immediate` du helper pour des actions du panneau (§5.6).
pub fn immediate_request(
    actions: Vec<serde_json::Value>,
    secrets: Vec<glfos_panel_api::SecretId>,
) -> ApplyRequest {
    ApplyRequest::new(
        HelperCommand::Immediate,
        ApplyPlan {
            rebuild: RebuildMode::None,
            wiring: vec![],
            panels: vec![PanelPlan {
                panel: DESCRIPTOR.id.to_owned(),
                data_version: DESCRIPTOR.data_version,
                files: vec![],
                actions,
            }],
            secrets,
        },
    )
}

/// Écriture par le helper (pkexec).
pub struct HelperCredentialsStore {
    executor: Arc<dyn PrivilegedExecutor>,
    dry_run: bool,
}

impl HelperCredentialsStore {
    /// Magasin branché sur l'exécuteur du helper.
    pub fn new(executor: Arc<dyn PrivilegedExecutor>, dry_run: bool) -> Self {
        HelperCredentialsStore { executor, dry_run }
    }
}

impl CredentialsStore for HelperCredentialsStore {
    fn write(&self, request: &CredentialsRequest) -> Result<(), CredentialsError> {
        let id = SambaAction::credentials_secret_id();
        let action = SambaAction::WriteCredentialsFile {
            name: request.name.clone(),
            username: request.username.clone(),
            domain: request.domain.clone(),
            secret: id.clone(),
        };
        let secret = Secret::new(
            id.clone(),
            SecretString::from(request.password.expose_secret().to_owned()),
        );
        let mut events = VecEventSink::default();
        let outcome = self
            .executor
            .execute(
                &immediate_request(vec![action.to_value()], vec![id]),
                &[secret],
                ExecutionOptions {
                    dry_run: self.dry_run,
                },
                &mut events as &mut dyn EventSink,
            )
            .map_err(|e| CredentialsError::Failed(e.to_string()))?;
        match outcome {
            ExecutionOutcome::Exited(HelperExit::Success) => Ok(()),
            ExecutionOutcome::AuthenticationCancelled => Err(CredentialsError::Cancelled),
            ExecutionOutcome::Exited(exit) => Err(CredentialsError::Failed(
                events
                    .events
                    .iter()
                    .rev()
                    .find_map(|e| match e {
                        Event::Result { message, .. } => message.clone(),
                        _ => None,
                    })
                    .unwrap_or_else(|| format!("helper exited with {exit:?}")),
            )),
            ExecutionOutcome::Abnormal(reason) => Err(CredentialsError::Failed(reason)),
        }
    }
}

/// Doublure du mode `--demo` : retient les noms, n'écrit rien.
#[derive(Debug, Default)]
pub struct MemoryCredentialsStore {
    written: Mutex<Vec<String>>,
}

impl MemoryCredentialsStore {
    /// Noms écrits jusqu'ici.
    pub fn written(&self) -> Vec<String> {
        self.written.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl CredentialsStore for MemoryCredentialsStore {
    fn write(&self, request: &CredentialsRequest) -> Result<(), CredentialsError> {
        if let Ok(mut g) = self.written.lock() {
            g.push(request.name.clone());
        }
        Ok(())
    }
}

/// Noms des fichiers d'identifiants existants (dossier absent : liste vide ;
/// autre erreur : propagée, jamais une liste vide à la place).
pub fn list_files(fs: &dyn FileSystem, dir: &Path) -> Result<Vec<String>, String> {
    match fs.metadata(dir) {
        Ok(None) => Ok(Vec::new()),
        Ok(Some(_)) => {
            let mut names = fs.list_dir(dir).map_err(|e| e.to_string())?;
            names.sort();
            Ok(names)
        }
        Err(e) => Err(e.to_string()),
    }
}
