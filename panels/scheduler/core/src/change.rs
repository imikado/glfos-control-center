//! Orchestration d'un changement d'ordonnanceur : `scx_loader` d'abord, puis
//! le choix de démarrage enregistré, qui suit (comme glf-scx). Les deux
//! fonctionnalités restent indépendantes : seul cet assemblage les relie.

use std::sync::Arc;

use crate::boot::domain::BootStore;
use crate::boot::BootOutcome;
use crate::live::domain::{LivePoll, SchedulerService, ServiceError};
use crate::shared::{boot_sync, BootChoice, BootSync, Intent, Mode};

/// Tâche de travail d'un changement.
pub type ChangeJob = Box<dyn FnOnce() -> ChangeOutcome + Send>;

/// Résultat d'un changement.
#[derive(Debug)]
pub struct ChangeOutcome {
    /// Changement réellement demandé (mode ramené à `Auto` si l'ordonnanceur
    /// n'a pas de réglages pour lui).
    pub intent: Intent,
    /// Modes de l'ordonnanceur, s'ils ont été demandés.
    pub modes: Option<(String, Vec<Mode>)>,
    /// Issue de l'appel à `scx_loader`.
    pub result: Result<(), ServiceError>,
    /// Mise à jour du choix de démarrage, si elle a eu lieu.
    pub boot: Option<BootOutcome>,
    /// Relevé de l'état réel après le changement.
    pub poll: LivePoll,
}

/// Ce que l'interface dit à l'utilisateur après une action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Feedback {
    /// Rien à dire.
    Done,
    /// polkit a refusé ou la fenêtre de mot de passe a été fermée.
    Denied,
    /// `scx_loader` a refusé ou échoué (message en anglais).
    Failed(String),
    /// Le choix de démarrage n'a pas pu être mis à jour (message en anglais).
    BootFailed(String),
}

/// Paramètres capturés par la tâche.
pub struct ChangeParams {
    /// Service `scx_loader`.
    pub service: Arc<dyn SchedulerService>,
    /// Fichier de démarrage.
    pub store: Arc<dyn BootStore>,
    /// Choix de démarrage enregistré.
    pub saved: Option<BootChoice>,
    /// Modes connus pour l'ordonnanceur demandé, s'ils le sont déjà.
    pub known_modes: Option<Vec<Mode>>,
    /// Délai avant relecture.
    pub settle: std::time::Duration,
}

/// Construit la tâche d'un changement (`intent` déjà fixé dans le modèle).
pub fn change_job(intent: Intent, params: ChangeParams) -> ChangeJob {
    Box::new(move || {
        let ChangeParams {
            service,
            store,
            saved,
            known_modes,
            settle,
        } = params;
        let mut modes = None;
        let mut intent = intent;
        if let Intent::Apply { sched, mode } = &mut intent {
            let list = match known_modes {
                Some(list) => list,
                None => {
                    let fetched = service
                        .modes(sched)
                        .unwrap_or_else(|_| Mode::CARDS.to_vec());
                    modes = Some((sched.clone(), fetched.clone()));
                    fetched
                }
            };
            if !list.contains(mode) {
                *mode = Mode::Auto;
            }
        }
        let result = match &intent {
            Intent::Apply { sched, mode } => service.switch(sched, *mode),
            Intent::Stop => service.stop(),
        };
        let mut boot = None;
        if result.is_ok() {
            std::thread::sleep(settle);
            boot = match boot_sync(saved.as_ref(), &intent) {
                Some(BootSync::Set(choice)) => Some(run_boot(store.as_ref(), Some(&choice))),
                Some(BootSync::Clear) => Some(run_boot(store.as_ref(), None)),
                None => None,
            };
        }
        let poll = LivePoll {
            kernel: service.kernel(),
            loader: service.state(),
            modes: None,
        };
        ChangeOutcome {
            intent,
            modes,
            result,
            boot,
            poll,
        }
    })
}

fn run_boot(store: &dyn BootStore, choice: Option<&BootChoice>) -> BootOutcome {
    let result = match choice {
        Some(choice) => store.set(choice),
        None => store.clear(),
    };
    BootOutcome {
        result,
        read: store.read(),
    }
}
