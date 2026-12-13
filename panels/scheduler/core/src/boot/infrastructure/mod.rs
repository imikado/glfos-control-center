//! Adaptateurs du port `BootStore`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use glfos_core::contract::{ExecutionOptions, ExecutionOutcome, FileSystem, PrivilegedExecutor};
use glfos_core::entity::HelperExit;
use glfos_panel_api::{Event, EventSink, VecEventSink};

use super::domain::{immediate_request, BootRead, BootStore, StoreError};
use crate::privileged::SchedulerAction;
use crate::shared::BootChoice;

/// Lecture directe du fichier, écriture par le helper (`pkexec`).
pub struct HelperBootStore {
    fs: Arc<dyn FileSystem>,
    executor: Arc<dyn PrivilegedExecutor>,
    /// Chemin réel du fichier (sous `GLFOS_CC_ROOT` en bac à sable).
    path: PathBuf,
}

impl HelperBootStore {
    /// Adaptateur lisant `path` par `fs` et écrivant par `executor`.
    pub fn new(
        fs: Arc<dyn FileSystem>,
        executor: Arc<dyn PrivilegedExecutor>,
        path: PathBuf,
    ) -> Self {
        HelperBootStore { fs, executor, path }
    }

    fn run(&self, action: &SchedulerAction) -> Result<(), StoreError> {
        let mut events = VecEventSink::default();
        let outcome = self
            .executor
            .execute(
                &immediate_request(action),
                &[],
                ExecutionOptions::default(),
                &mut events as &mut dyn EventSink,
            )
            .map_err(|e| StoreError::Failed(e.to_string()))?;
        match outcome {
            ExecutionOutcome::Exited(HelperExit::Success) => Ok(()),
            ExecutionOutcome::AuthenticationCancelled => Err(StoreError::Cancelled),
            ExecutionOutcome::Exited(exit) => Err(StoreError::Failed(
                result_message(&events).unwrap_or_else(|| format!("helper exited with {exit:?}")),
            )),
            ExecutionOutcome::Abnormal(reason) => Err(StoreError::Failed(reason)),
        }
    }
}

/// Message du dernier événement `result` du helper.
fn result_message(events: &VecEventSink) -> Option<String> {
    events.events.iter().rev().find_map(|event| match event {
        Event::Result { message, .. } => message.clone(),
        _ => None,
    })
}

impl BootStore for HelperBootStore {
    fn read(&self) -> BootRead {
        match self.fs.read(&self.path) {
            Ok(None) => Ok(None),
            Ok(Some(bytes)) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
            Err(e) => Err(StoreError::Failed(e.to_string())),
        }
    }

    fn set(&self, choice: &BootChoice) -> Result<(), StoreError> {
        self.run(&SchedulerAction::set(choice))
    }

    fn clear(&self) -> Result<(), StoreError> {
        self.run(&SchedulerAction::clear())
    }
}

/// Fichier gardé en mémoire (mode `--demo` : aucun accès au système).
#[derive(Debug, Default)]
pub struct MemoryBootStore {
    content: Mutex<Option<String>>,
}

impl MemoryBootStore {
    /// Fichier initial (`None` : absent).
    pub fn new(content: Option<String>) -> Self {
        MemoryBootStore {
            content: Mutex::new(content),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.content
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl BootStore for MemoryBootStore {
    fn read(&self) -> BootRead {
        Ok(self.lock().clone())
    }

    fn set(&self, choice: &BootChoice) -> Result<(), StoreError> {
        *self.lock() = Some(choice.to_toml());
        Ok(())
    }

    fn clear(&self) -> Result<(), StoreError> {
        *self.lock() = None;
        Ok(())
    }
}
