//! Fonctionnalité `live` du panneau `scheduler` (§4.8) : l'ordonnanceur
//! sched-ext qui tourne, piloté par `scx_loader` sur D-Bus. Réglage
//! **immédiat** (§3.3, §5.6) : l'état affiché est celui relu du service, rien
//! n'entre dans les modifications en attente.
//!
//! - `domain/` : modèle, port `SchedulerService`, **sans E/S** ;
//! - `infrastructure/` : adaptateurs du port (D-Bus, mémoire pour `--demo`).

pub mod domain;
pub mod infrastructure;

use std::sync::Arc;
use std::time::Duration;

use crate::shared::{BootChoice, Intent};
use domain::{LiveModel, LivePoll, SchedulerService, ServiceError};

/// `scx_loader` répond avant que l'ordonnanceur soit chargé : on attend avant
/// de relire l'état.
pub const SETTLE: Duration = Duration::from_millis(1500);

/// Relevé de l'état réel : tâche de travail.
pub type PollJob = Box<dyn FnOnce() -> LivePoll + Send>;

/// État de la fonctionnalité.
pub struct Live {
    service: Arc<dyn SchedulerService>,
    model: LiveModel,
    settle: Duration,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl Live {
    /// Fonctionnalité pilotant `service`.
    pub fn new(service: Arc<dyn SchedulerService>) -> Self {
        Live {
            service,
            model: LiveModel::default(),
            settle: SETTLE,
        }
    }

    /// Délai avant relecture après un changement (nul dans les tests).
    pub fn with_settle(mut self, settle: Duration) -> Self {
        self.settle = settle;
        self
    }

    /// Modèle courant, pour les pages.
    pub fn model(&self) -> &LiveModel {
        &self.model
    }

    /// Service, pour les tâches de travail.
    pub fn service(&self) -> Arc<dyn SchedulerService> {
        Arc::clone(&self.service)
    }

    /// Tâche de relevé : noyau, état de `scx_loader`, modes de l'ordonnanceur
    /// choisi s'ils manquent. Utilisée au chargement et toutes les 2 s.
    pub fn poll_job(&self) -> PollJob {
        let service = self.service();
        let wanted = self.model.modes_wanted();
        Box::new(move || poll(service.as_ref(), wanted))
    }

    /// Cas d'usage : intègre un relevé.
    pub fn apply_poll(&mut self, poll: LivePoll, boot: Option<&BootChoice>) {
        self.model.apply_poll(poll, boot);
    }

    /// Cas d'usage : change l'ordonnanceur choisi sans rien lancer.
    pub fn select_scheduler(&mut self, sched: &str) {
        self.model.select_scheduler(sched);
    }

    /// Intègre la liste des modes d'un ordonnanceur.
    pub fn set_model_modes(&mut self, sched: String, modes: Vec<crate::shared::Mode>) {
        self.model.set_modes(sched, modes);
    }

    /// Cas d'usage : fixe le choix avant l'appel (voir [`LiveModel::pin`]).
    pub fn pin(&mut self, intent: &Intent) {
        self.model.pin(intent);
    }

    /// Délai avant relecture après un changement.
    pub fn settle(&self) -> Duration {
        self.settle
    }
}

fn poll(service: &dyn SchedulerService, wanted: Option<String>) -> LivePoll {
    let kernel = service.kernel();
    if matches!(
        kernel,
        domain::KernelState::Unsupported | domain::KernelState::Unreadable(_)
    ) {
        return LivePoll {
            kernel,
            loader: Err(ServiceError::Unavailable(String::from("no sched_ext"))),
            modes: None,
        };
    }
    let loader = service.state();
    let modes = match (&loader, wanted) {
        (Ok(_), Some(sched)) => service.modes(&sched).ok().map(|m| (sched, m)),
        _ => None,
    };
    LivePoll {
        kernel,
        loader,
        modes,
    }
}
