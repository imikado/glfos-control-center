//! Panneau « Processeur » (`scheduler`, groupe `system`) : métier, sans GTK.
//!
//! Ce panneau est **le premier à réglages immédiats** (§3.3, §5.6) : il ne
//! contribue à aucune reconstruction (aucun fichier `.nix`, aucune
//! contribution en attente). Il agit en direct :
//!
//! - `live/` : `scx_loader` par D-Bus (le service gère lui-même polkit) ;
//! - `boot/` : ordonnanceur relancé au démarrage, écrit par les actions
//!   immédiates `SetBootScheduler` / `ClearBootScheduler` du helper
//!   ([`privileged`]) ;
//! - `shared/` : liste fermée des ordonnanceurs, modes, format du fichier de
//!   démarrage (partagés avec le handler du helper).
//!
//! Ce fichier **assemble** les fonctionnalités (§4.8) et implémente
//! `PanelBackend` en leur déléguant ; [`change`] relie les deux pour qu'un
//! changement mette le choix de démarrage au pas.

pub mod boot;
pub mod change;
pub mod live;
pub mod privileged;
pub mod shared;

use std::sync::Arc;

use glfos_core::contract::{Ports, RunMode};
use glfos_panel_api::{
    Availability, ChangeDescription, Contribution, Issue, LoadJob, Loaded, PanelBackend,
    PanelDescriptor, PanelError, PanelGroup, PrivilegedHandler, ValidationError,
};

use boot::domain::{BootRead, BootStore, StoreError};
use boot::infrastructure::{HelperBootStore, MemoryBootStore};
use boot::{Boot, BootOutcome};
use change::{change_job, ChangeJob, ChangeOutcome, ChangeParams, Feedback};
use live::domain::{KernelState, LivePoll, LoaderStatus, SchedulerService, ServiceError};
use live::infrastructure::{
    DbusSchedulerService, DemoScenario, DemoSchedulerService, KERNEL_STATE,
};
use live::{Live, PollJob};
use privileged::SchedulerHandler;
use shared::{BootChoice, Intent, BOOT_FILE};

/// Descripteur du panneau (§4.3). Titre et mots-clés sont des msgids
/// gettext, en anglais (§8.4). Aucun fichier géré : réglages immédiats.
pub static DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "scheduler",
    title: "Processor",
    icon_name: "org.glfos.scx-symbolic",
    group: PanelGroup::System,
    order: 500,
    keywords: &[
        "processor",
        "scheduler",
        "cpu",
        "sched-ext",
        "scx",
        "gaming",
        "latency",
    ],
    managed_files: &[],
    legacy_files: &[],
    data_version: 1,
};

/// Convention du registre : descripteur statique.
pub fn descriptor() -> &'static PanelDescriptor {
    &DESCRIPTOR
}

/// Convention du registre : type concret du backend.
pub type Backend = SchedulerBackend;

/// Convention du registre : construction du backend avec les ports partagés.
pub fn backend(ports: &Ports) -> Backend {
    match ports.mode {
        RunMode::Demo => {
            let scenario = demo_scenario(std::env::var("GLFOS_CC_DEMO").ok().as_deref());
            let boot = BootChoice {
                sched: String::from("scx_lavd"),
                mode: shared::Mode::Gaming,
            };
            SchedulerBackend::with_parts(
                Arc::new(DemoSchedulerService::new(scenario)),
                Arc::new(MemoryBootStore::new(Some(boot.to_toml()))),
            )
        }
        RunMode::System => SchedulerBackend::with_parts(
            Arc::new(DbusSchedulerService::new(
                ports.fs.clone(),
                ports.paths.resolve(std::path::Path::new(KERNEL_STATE)),
            )),
            Arc::new(HelperBootStore::new(
                ports.fs.clone(),
                ports.executor.clone(),
                ports.paths.resolve(std::path::Path::new(BOOT_FILE)),
            )),
        ),
    }
}

/// Scénario du mode `--demo` d'après `GLFOS_CC_DEMO` (liste séparée par des
/// virgules) : `scx-missing`, `scx-kernel`, `scx-denied`.
pub fn demo_scenario(list: Option<&str>) -> DemoScenario {
    let has = |name: &str| list.is_some_and(|l| l.split(',').any(|t| t.trim() == name));
    if has("scx-missing") {
        DemoScenario::LoaderMissing
    } else if has("scx-kernel") {
        DemoScenario::KernelUnsupported
    } else if has("scx-denied") {
        DemoScenario::PolkitDenied
    } else {
        DemoScenario::Working
    }
}

/// Convention du registre : handler des actions root.
pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>> {
    Some(Box::new(SchedulerHandler))
}

/// Résultat de la tâche de chargement.
#[derive(Debug)]
struct Snapshot {
    poll: LivePoll,
    boot: Option<String>,
}

#[derive(Debug)]
enum State {
    NotLoaded,
    Ready,
    Degraded(Vec<Issue>),
}

/// Backend du panneau `scheduler`.
pub struct SchedulerBackend {
    state: State,
    live: Live,
    boot: Boot,
}

impl std::fmt::Debug for SchedulerBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchedulerBackend")
            .field("state", &self.state)
            .field("live", &self.live)
            .field("boot", &self.boot)
            .finish()
    }
}

impl SchedulerBackend {
    /// Backend piloté par ces adaptateurs (tests, `--demo`, système).
    pub fn with_parts(service: Arc<dyn SchedulerService>, store: Arc<dyn BootStore>) -> Self {
        SchedulerBackend {
            state: State::NotLoaded,
            live: Live::new(service),
            boot: Boot::new(store),
        }
    }

    /// Délai avant relecture après un changement (nul dans les tests).
    pub fn with_settle(mut self, settle: std::time::Duration) -> Self {
        self.live = self.live.with_settle(settle);
        self
    }

    /// Fonctionnalité `live` (lecture, pour les pages).
    pub fn live(&self) -> &Live {
        &self.live
    }

    /// Fonctionnalité `boot` (lecture, pour les pages).
    pub fn boot(&self) -> &Boot {
        &self.boot
    }

    /// Le panneau peut agir : chargé, noyau et `scx_loader` présents.
    pub fn is_operational(&self) -> bool {
        matches!(self.state, State::Ready) && self.service_issue().is_none()
    }

    /// Cas d'usage : choisit l'ordonnanceur sans rien lancer (arrêté).
    pub fn select_scheduler(&mut self, sched: &str) {
        self.live.select_scheduler(sched);
    }

    /// Tâche de relevé périodique (toutes les 2 s, panneau visible, §6.6).
    pub fn poll_job(&self) -> PollJob {
        self.live.poll_job()
    }

    /// Cas d'usage : intègre un relevé.
    pub fn apply_poll(&mut self, poll: LivePoll) {
        let boot = self.boot.choice().cloned();
        self.live.apply_poll(poll, boot.as_ref());
    }

    /// Cas d'usage : fixe le choix puis renvoie la tâche du changement
    /// (lancer, changer de mode ou d'ordonnanceur, arrêter).
    pub fn begin_change(&mut self, intent: Intent) -> ChangeJob {
        self.live.pin(&intent);
        let wanted = self.live.model().modes_wanted();
        let known_modes = wanted.is_none().then(|| self.live.model().modes.clone());
        change_job(
            intent,
            ChangeParams {
                service: self.live.service(),
                store: self.boot.store(),
                saved: self.boot.choice().cloned(),
                known_modes,
                settle: self.live.settle(),
            },
        )
    }

    /// Intègre le résultat d'un changement.
    pub fn finish_change(&mut self, outcome: ChangeOutcome) -> Feedback {
        let ChangeOutcome {
            intent,
            modes,
            result,
            boot,
            poll,
        } = outcome;
        self.live.pin(&intent);
        if let Some((sched, modes)) = modes {
            self.live.set_model_modes(sched, modes);
        }
        let mut feedback = match result {
            Ok(()) => Feedback::Done,
            Err(ServiceError::Denied) => Feedback::Denied,
            Err(ServiceError::Unavailable(m) | ServiceError::Failed(m)) => Feedback::Failed(m),
        };
        if let Some(boot) = boot {
            if let Err(error) = self.boot.apply(boot) {
                if feedback == Feedback::Done {
                    feedback = boot_feedback(error);
                }
            }
        }
        self.apply_poll(poll);
        feedback
    }

    /// Cas d'usage : tâche qui enregistre le choix courant pour le démarrage
    /// (`SetBootScheduler`) ou qui revient au défaut (`ClearBootScheduler`).
    pub fn boot_job(&self, enable: bool) -> Box<dyn FnOnce() -> BootOutcome + Send> {
        if enable {
            let model = self.live.model();
            self.boot.set_job(BootChoice {
                sched: model.selection.sched.clone(),
                mode: model.selection.mode,
            })
        } else {
            self.boot.clear_job()
        }
    }

    /// Intègre le résultat de [`boot_job`](Self::boot_job).
    pub fn finish_boot(&mut self, outcome: BootOutcome) -> Feedback {
        match self.boot.apply(outcome) {
            Ok(()) => Feedback::Done,
            Err(error) => boot_feedback(error),
        }
    }

    /// Problème qui empêche d'agir (noyau sans sched-ext, `scx_loader` absent).
    fn service_issue(&self) -> Option<Issue> {
        let model = self.live.model();
        if model.kernel_unsupported() {
            return Some(
                Issue::error("Your kernel can't run these schedulers")
                    .with_detail("GLF-scx needs a Linux kernel with sched-ext (6.12 or newer)."),
            );
        }
        match &model.status {
            LoaderStatus::Missing => Some(
                Issue::error("The scx_loader service isn't available")
                    .with_detail("Turn on GLF-scx in your GLF-OS configuration, then rebuild."),
            ),
            _ => None,
        }
    }

    fn degrade(&mut self, issues: Vec<Issue>) {
        self.boot.unload();
        self.state = State::Degraded(issues);
    }
}

fn boot_feedback(error: StoreError) -> Feedback {
    match error {
        StoreError::Cancelled => Feedback::Denied,
        StoreError::Failed(message) => Feedback::BootFailed(message),
    }
}

impl PanelBackend for SchedulerBackend {
    fn descriptor(&self) -> &'static PanelDescriptor {
        &DESCRIPTOR
    }

    fn load_job(&self) -> LoadJob {
        let poll = self.live.poll_job();
        let store = self.boot.store();
        Box::new(move || {
            let boot: BootRead = store.read();
            // Lecture du fichier d'état du noyau en échec : `Degraded` (§4.3).
            let poll = poll();
            if let KernelState::Unreadable(message) = &poll.kernel {
                return Err(PanelError::Read {
                    path: KERNEL_STATE.into(),
                    message: message.clone(),
                });
            }
            let boot = boot.map_err(|e| PanelError::Read {
                path: BOOT_FILE.into(),
                message: match e {
                    StoreError::Cancelled => String::from("cancelled"),
                    StoreError::Failed(message) => message,
                },
            })?;
            Ok(Loaded::new(Snapshot { poll, boot }))
        })
    }

    fn on_loaded(&mut self, loaded: Loaded) -> Result<(), PanelError> {
        let snapshot = loaded.downcast::<Snapshot>()?;
        self.boot.load(snapshot.boot.as_deref());
        self.apply_poll(snapshot.poll);
        self.state = State::Ready;
        Ok(())
    }

    fn on_load_failed(&mut self, error: PanelError) {
        let issue = match &error {
            PanelError::Read { path, message } | PanelError::Parse { path, message } => {
                Issue::error("The scheduler settings cannot be read")
                    .with_path(path.clone())
                    .with_detail(message.clone())
            }
            other => {
                Issue::error("The Processor panel cannot be loaded").with_detail(other.to_string())
            }
        };
        self.degrade(vec![issue]);
    }

    fn availability(&self) -> Availability {
        match &self.state {
            State::NotLoaded => Availability::Available,
            State::Degraded(issues) => Availability::Degraded(issues.clone()),
            // `scx_loader` absent ou noyau sans sched-ext : prérequis manquant
            // (`health`), pas une erreur de lecture ; le panneau reste visible.
            State::Ready => Availability::Available,
        }
    }

    fn health(&self) -> Vec<Issue> {
        match &self.state {
            State::Degraded(issues) => issues.clone(),
            State::Ready => self.service_issue().into_iter().collect(),
            State::NotLoaded => vec![],
        }
    }

    /// Réglages immédiats : jamais de modification en attente (§3.3).
    fn has_pending_changes(&self) -> bool {
        false
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        vec![]
    }

    fn validate(&self) -> Result<(), Vec<ValidationError>> {
        Ok(())
    }

    /// Toujours vide (réglages immédiats) ; refusée en `Degraded` (§4.3).
    fn contribution(&self) -> Result<Contribution, PanelError> {
        match &self.state {
            State::NotLoaded => Err(PanelError::NotLoaded),
            State::Degraded(issues) => Err(PanelError::Degraded(issues.clone())),
            State::Ready => Ok(Contribution::empty()),
        }
    }

    fn discard(&mut self) {}
}

#[cfg(test)]
mod tests;
