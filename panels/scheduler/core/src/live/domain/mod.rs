//! Domaine de la fonctionnalité `live` : état réel de `scx_loader`, port
//! `SchedulerService`, choix en cours, **sans E/S** (§4.1, §4.8, §5.6).

use crate::shared::{is_offered, BootChoice, Intent, Mode, DEFAULT_SCHED};

/// Échec d'un appel à `scx_loader`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceError {
    /// Bus injoignable ou `scx_loader` absent du bus.
    Unavailable(String),
    /// polkit a refusé, ou la fenêtre de mot de passe a été fermée.
    Denied,
    /// Autre échec, message en anglais.
    Failed(String),
}

/// Ce que `scx_loader` annonce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderState {
    /// `None` quand `scx_loader` ne fait tourner aucun ordonnanceur.
    pub sched: Option<String>,
    /// Mode en cours (seulement si un ordonnanceur tourne).
    pub mode: Option<Mode>,
}

/// Prise en charge de sched-ext par le noyau en cours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KernelState {
    /// Pas de sched-ext (noyau trop ancien ou sans l'option).
    Unsupported,
    /// Pris en charge ; `enabled` : un ordonnanceur est vraiment chargé.
    Supported {
        /// Un ordonnanceur sched-ext tourne, vu par le noyau.
        enabled: bool,
    },
    /// Le fichier d'état existe mais ne peut pas être lu (droits, E/S) : jamais
    /// confondu avec « non pris en charge » (§4.3, `Degraded`).
    Unreadable(String),
}

/// Service `scx_loader` (D-Bus, `org.scx.Loader`) et état du noyau. La
/// lecture ne demande aucun droit ; `switch` et `stop` passent par polkit,
/// qui gère lui-même l'autorisation : pas besoin du helper (§5.6).
///
/// **Bloquant** : à appeler hors du thread GTK.
pub trait SchedulerService: Send + Sync {
    /// État du noyau (`/sys/kernel/sched_ext/state`).
    fn kernel(&self) -> KernelState;
    /// État annoncé par `scx_loader` (il n'émet pas `PropertiesChanged`).
    fn state(&self) -> Result<LoaderState, ServiceError>;
    /// Modes ayant des réglages propres pour `sched` (`Auto` toujours).
    fn modes(&self, sched: &str) -> Result<Vec<Mode>, ServiceError>;
    /// Lance `sched` dans `mode`, en remplaçant celui qui tourne.
    fn switch(&self, sched: &str, mode: Mode) -> Result<(), ServiceError>;
    /// Arrête l'ordonnanceur.
    fn stop(&self) -> Result<(), ServiceError>;
}

/// Disponibilité du service, vue de l'interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoaderStatus {
    /// Pas encore interrogé.
    Unknown,
    /// Répond.
    Available,
    /// Absent du bus : module GLF OS non activé.
    Missing,
    /// Interrogation en échec (passager, l'état affiché est conservé).
    Failing(String),
}

/// Relevé de l'état réel (chargement, puis toutes les 2 s).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePoll {
    /// Noyau.
    pub kernel: KernelState,
    /// État de `scx_loader`.
    pub loader: Result<LoaderState, ServiceError>,
    /// Modes de l'ordonnanceur demandé, avec son nom.
    pub modes: Option<(String, Vec<Mode>)>,
}

/// Ordonnanceur et mode choisis dans l'interface, qu'un ordonnanceur
/// tourne ou non.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// Ordonnanceur.
    pub sched: String,
    /// Mode.
    pub mode: Mode,
}

impl Default for Selection {
    fn default() -> Self {
        Selection {
            sched: DEFAULT_SCHED.to_owned(),
            mode: Mode::Gaming,
        }
    }
}

/// État de la page `live`, sans E/S.
#[derive(Debug, Clone)]
pub struct LiveModel {
    /// Noyau, tel que relu.
    pub kernel: KernelState,
    /// Service.
    pub status: LoaderStatus,
    /// Ce que fait vraiment `scx_loader`.
    pub live: LoaderState,
    /// Choix de l'interface.
    pub selection: Selection,
    /// Modes avec réglages pour `selection.sched`.
    pub modes: Vec<Mode>,
    modes_for: String,
    /// Au moins un relevé a abouti.
    pub ready: bool,
}

impl Default for LiveModel {
    fn default() -> Self {
        LiveModel {
            kernel: KernelState::Supported { enabled: false },
            status: LoaderStatus::Unknown,
            live: LoaderState {
                sched: None,
                mode: None,
            },
            selection: Selection::default(),
            modes: Mode::CARDS.to_vec(),
            modes_for: String::new(),
            ready: false,
        }
    }
}

impl LiveModel {
    /// L'ordonnanceur est actif (annoncé par `scx_loader`, ou chargé selon le noyau).
    pub fn active(&self) -> bool {
        self.live.sched.is_some() || self.kernel_enabled()
    }

    /// Le noyau dit qu'un ordonnanceur sched-ext est chargé.
    pub fn kernel_enabled(&self) -> bool {
        matches!(self.kernel, KernelState::Supported { enabled: true })
    }

    /// Le noyau ne sait pas charger d'ordonnanceur.
    pub fn kernel_unsupported(&self) -> bool {
        self.kernel == KernelState::Unsupported
    }

    /// Ce que l'interrupteur « activer » lance : le choix de l'interface.
    pub fn target(&self) -> Intent {
        Intent::Apply {
            sched: self.selection.sched.clone(),
            mode: self.selection.mode,
        }
    }

    /// Fixe le choix avant tout appel, pour qu'un relevé en cours ne ramène
    /// pas l'ancien (comme glf-scx).
    pub fn pin(&mut self, intent: &Intent) {
        if let Intent::Apply { sched, mode } = intent {
            self.selection = Selection {
                sched: sched.clone(),
                mode: *mode,
            };
        }
    }

    /// Change l'ordonnanceur choisi sans rien lancer (ordonnanceur arrêté).
    pub fn select_scheduler(&mut self, sched: &str) {
        if is_offered(sched) {
            self.selection.sched = sched.to_owned();
        }
    }

    /// Ordonnanceur dont on veut connaître les modes, s'il manque.
    pub fn modes_wanted(&self) -> Option<String> {
        (self.modes_for != self.selection.sched).then(|| self.selection.sched.clone())
    }

    /// Intègre un relevé. `boot` : choix de démarrage enregistré, qui
    /// initialise le choix de l'interface quand rien ne tourne (une fois).
    pub fn apply_poll(&mut self, poll: LivePoll, boot: Option<&BootChoice>) {
        if let KernelState::Unreadable(message) = poll.kernel {
            self.status = LoaderStatus::Failing(message);
            return;
        }
        let unsupported = poll.kernel == KernelState::Unsupported;
        self.kernel = poll.kernel;
        if unsupported {
            return;
        }
        match poll.loader {
            Ok(live) => {
                self.status = LoaderStatus::Available;
                // On suit ce qui tourne vraiment ; quand rien ne tourne, on part
                // du choix de démarrage une fois, puis on garde le choix fait.
                if let Some(sched) = live.sched.as_ref().filter(|s| is_offered(s)) {
                    self.selection = Selection {
                        sched: sched.clone(),
                        mode: live.mode.unwrap_or(Mode::Auto),
                    };
                } else if !self.ready {
                    if let Some(boot) = boot {
                        self.selection = Selection {
                            sched: boot.sched.clone(),
                            mode: boot.mode,
                        };
                    }
                }
                self.live = live;
                self.ready = true;
            }
            Err(ServiceError::Unavailable(_)) => self.status = LoaderStatus::Missing,
            Err(ServiceError::Denied) => {}
            Err(ServiceError::Failed(message)) => self.status = LoaderStatus::Failing(message),
        }
        if let Some((sched, modes)) = poll.modes {
            self.set_modes(sched, modes);
        }
    }

    /// Intègre la liste des modes d'un ordonnanceur.
    pub fn set_modes(&mut self, sched: String, modes: Vec<Mode>) {
        if sched == self.selection.sched {
            self.modes = modes;
            if !self.modes.contains(&self.selection.mode) {
                self.selection.mode = Mode::Auto;
            }
        }
        self.modes_for = sched;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(sched: &str, mode: Mode) -> LivePoll {
        LivePoll {
            kernel: KernelState::Supported { enabled: true },
            loader: Ok(LoaderState {
                sched: Some(sched.into()),
                mode: Some(mode),
            }),
            modes: None,
        }
    }

    fn idle() -> LivePoll {
        LivePoll {
            kernel: KernelState::Supported { enabled: false },
            loader: Ok(LoaderState {
                sched: None,
                mode: None,
            }),
            modes: None,
        }
    }

    #[test]
    fn follows_what_really_runs() {
        let mut model = LiveModel::default();
        model.apply_poll(running("scx_rusty", Mode::PowerSave), None);
        assert!(model.active());
        assert_eq!(model.selection.sched, "scx_rusty");
        assert_eq!(model.selection.mode, Mode::PowerSave);
    }

    #[test]
    fn idle_starts_from_the_boot_choice_once() {
        let boot = BootChoice {
            sched: "scx_cosmos".into(),
            mode: Mode::LowLatency,
        };
        let mut model = LiveModel::default();
        model.apply_poll(idle(), Some(&boot));
        assert!(!model.active());
        assert_eq!(model.selection.sched, "scx_cosmos");
        model.select_scheduler("scx_flash");
        model.apply_poll(idle(), Some(&boot));
        assert_eq!(model.selection.sched, "scx_flash");
    }

    #[test]
    fn unknown_running_scheduler_keeps_the_selection() {
        let mut model = LiveModel::default();
        model.apply_poll(running("scx_other", Mode::Auto), None);
        assert!(model.active());
        assert_eq!(model.selection, Selection::default());
    }

    #[test]
    fn kernel_without_sched_ext_stops_there() {
        let mut model = LiveModel::default();
        model.apply_poll(
            LivePoll {
                kernel: KernelState::Unsupported,
                loader: Err(ServiceError::Unavailable("x".into())),
                modes: None,
            },
            None,
        );
        assert!(model.kernel_unsupported());
        assert_eq!(model.status, LoaderStatus::Unknown);
    }

    #[test]
    fn missing_and_failing_service() {
        let mut model = LiveModel::default();
        let poll = |e| LivePoll {
            kernel: KernelState::Supported { enabled: false },
            loader: Err(e),
            modes: None,
        };
        model.apply_poll(poll(ServiceError::Unavailable("gone".into())), None);
        assert_eq!(model.status, LoaderStatus::Missing);
        model.apply_poll(poll(ServiceError::Failed("boom".into())), None);
        assert_eq!(model.status, LoaderStatus::Failing("boom".into()));
        model.apply_poll(idle(), None);
        assert_eq!(model.status, LoaderStatus::Available);
    }

    #[test]
    fn modes_without_settings_fall_back_to_auto() {
        let mut model = LiveModel::default();
        model.pin(&Intent::Apply {
            sched: "scx_flash".into(),
            mode: Mode::Gaming,
        });
        assert_eq!(model.modes_wanted().as_deref(), Some("scx_flash"));
        model.set_modes("scx_flash".into(), vec![Mode::Auto, Mode::PowerSave]);
        assert_eq!(model.selection.mode, Mode::Auto);
        assert_eq!(model.modes_wanted(), None);
    }

    #[test]
    fn pin_ignores_stop() {
        let mut model = LiveModel::default();
        model.pin(&Intent::Stop);
        assert_eq!(model.selection, Selection::default());
    }
}
