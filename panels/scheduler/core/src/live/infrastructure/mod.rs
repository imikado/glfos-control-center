//! Adaptateurs du port `SchedulerService` : D-Bus (`org.scx.Loader`) et
//! simulation en mémoire pour `--demo`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use glfos_core::contract::FileSystem;
use glfos_system::dbus::{zvariant::Value, Bus, DbusClient, DbusError};

use super::domain::{KernelState, LoaderState, SchedulerService, ServiceError};
use crate::shared::Mode;

const NAME: &str = "org.scx.Loader";
const PATH: &str = "/org/scx/Loader";
const IFACE: &str = "org.scx.Loader";

/// Chemin système de l'état de sched-ext dans le noyau.
pub const KERNEL_STATE: &str = "/sys/kernel/sched_ext/state";

/// Délai d'une lecture ; `switch` et `stop` n'en ont pas (polkit peut
/// attendre un mot de passe).
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Client D-Bus réel de `scx_loader`.
pub struct DbusSchedulerService {
    fs: Arc<dyn FileSystem>,
    /// Chemin réel de l'état du noyau (sous `GLFOS_CC_ROOT` en bac à sable).
    kernel_state: PathBuf,
    reader: Mutex<Option<DbusClient>>,
    writer: Mutex<Option<DbusClient>>,
}

impl DbusSchedulerService {
    /// Service lisant l'état du noyau dans `kernel_state` par `fs`.
    pub fn new(fs: Arc<dyn FileSystem>, kernel_state: PathBuf) -> Self {
        DbusSchedulerService {
            fs,
            kernel_state,
            reader: Mutex::new(None),
            writer: Mutex::new(None),
        }
    }

    /// Connexion paresseuse : le bus n'est joint que depuis une tâche de travail.
    fn client(
        slot: &Mutex<Option<DbusClient>>,
        timeout: Option<Duration>,
    ) -> Result<DbusClient, ServiceError> {
        let mut slot: MutexGuard<'_, Option<DbusClient>> =
            slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(client) = slot.as_ref() {
            return Ok(client.clone());
        }
        let client = DbusClient::connect(Bus::System, timeout).map_err(convert)?;
        *slot = Some(client.clone());
        Ok(client)
    }

    fn reader(&self) -> Result<DbusClient, ServiceError> {
        Self::client(&self.reader, Some(READ_TIMEOUT))
    }

    fn writer(&self) -> Result<DbusClient, ServiceError> {
        Self::client(&self.writer, None)
    }
}

fn convert(error: DbusError) -> ServiceError {
    match error {
        DbusError::Unavailable(message) => ServiceError::Unavailable(message),
        DbusError::Denied(_) => ServiceError::Denied,
        other => ServiceError::Failed(other.to_string()),
    }
}

/// Lit l'état du noyau ; une erreur de lecture vaut « non pris en charge »
/// seulement si le fichier est absent (autre erreur : on suppose pris en charge,
/// `scx_loader` dira la vérité).
fn read_kernel(fs: &dyn FileSystem, path: &std::path::Path) -> KernelState {
    match fs.read(path) {
        Ok(None) => KernelState::Unsupported,
        Ok(Some(bytes)) => KernelState::Supported {
            enabled: String::from_utf8_lossy(&bytes).trim() == "enabled",
        },
        Err(_) => KernelState::Supported { enabled: false },
    }
}

impl SchedulerService for DbusSchedulerService {
    fn kernel(&self) -> KernelState {
        read_kernel(self.fs.as_ref(), &self.kernel_state)
    }

    fn state(&self) -> Result<LoaderState, ServiceError> {
        let props = self
            .reader()?
            .get_all_properties(NAME, PATH, IFACE)
            .map_err(convert)?;
        let sched = props
            .get("CurrentScheduler")
            .and_then(|v| match &**v {
                Value::Str(s) => Some(s.to_string()),
                _ => None,
            })
            .filter(|s| s != "unknown");
        let mode = props
            .get("SchedulerMode")
            .and_then(|v| match &**v {
                Value::U32(n) => Some(*n),
                _ => None,
            })
            .and_then(Mode::from_u32);
        Ok(LoaderState {
            mode: sched.as_ref().and(mode),
            sched,
        })
    }

    fn modes(&self, sched: &str) -> Result<Vec<Mode>, ServiceError> {
        let (modes,): (Vec<u32>,) = self
            .reader()?
            .call(NAME, PATH, IFACE, "SchedulerModes", &(sched,))
            .map_err(convert)?;
        Ok(modes.into_iter().filter_map(Mode::from_u32).collect())
    }

    fn switch(&self, sched: &str, mode: Mode) -> Result<(), ServiceError> {
        self.writer()?
            .call_interactive::<_, ()>(
                NAME,
                PATH,
                IFACE,
                "SwitchScheduler",
                &(sched, mode as u32),
            )
            .map(drop)
            .map_err(convert)
    }

    fn stop(&self) -> Result<(), ServiceError> {
        self.writer()?
            .call_interactive::<_, ()>(NAME, PATH, IFACE, "StopScheduler", &())
            .map(drop)
            .map_err(convert)
    }
}

/// Ce que simule [`DemoSchedulerService`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoScenario {
    /// `scx_loader` répond et accepte tout.
    Working,
    /// `scx_loader` absent du bus.
    LoaderMissing,
    /// Noyau sans sched-ext.
    KernelUnsupported,
    /// polkit refuse les changements.
    PolkitDenied,
}

/// Service en mémoire pour `--demo` : aucun accès au système.
#[derive(Debug)]
pub struct DemoSchedulerService {
    scenario: DemoScenario,
    running: Mutex<LoaderState>,
    switches: Mutex<HashMap<String, Vec<Mode>>>,
}

impl DemoSchedulerService {
    /// Service démarrant sur LAVD en mode Jeu (`Working`), ou selon le scénario.
    pub fn new(scenario: DemoScenario) -> Self {
        // Cas limite : un ordonnanceur n'a pas de réglages pour tous les modes.
        let mut switches = HashMap::new();
        switches.insert("scx_flash".to_owned(), vec![Mode::Auto, Mode::PowerSave]);
        switches.insert("scx_rusty".to_owned(), vec![Mode::Auto]);
        DemoSchedulerService {
            scenario,
            running: Mutex::new(LoaderState {
                sched: Some("scx_lavd".into()),
                mode: Some(Mode::Gaming),
            }),
            switches: Mutex::new(switches),
        }
    }

    fn running(&self) -> MutexGuard<'_, LoaderState> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check_write(&self) -> Result<(), ServiceError> {
        match self.scenario {
            DemoScenario::PolkitDenied => Err(ServiceError::Denied),
            DemoScenario::LoaderMissing => Err(ServiceError::Unavailable("demo".into())),
            _ => Ok(()),
        }
    }
}

impl SchedulerService for DemoSchedulerService {
    fn kernel(&self) -> KernelState {
        match self.scenario {
            DemoScenario::KernelUnsupported => KernelState::Unsupported,
            _ => KernelState::Supported {
                enabled: self.running().sched.is_some(),
            },
        }
    }

    fn state(&self) -> Result<LoaderState, ServiceError> {
        match self.scenario {
            DemoScenario::LoaderMissing => Err(ServiceError::Unavailable(
                "org.freedesktop.DBus.Error.ServiceUnknown".into(),
            )),
            _ => Ok(self.running().clone()),
        }
    }

    fn modes(&self, sched: &str) -> Result<Vec<Mode>, ServiceError> {
        let table = self.switches.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(table.get(sched).cloned().unwrap_or_else(|| Mode::ALL.to_vec()))
    }

    fn switch(&self, sched: &str, mode: Mode) -> Result<(), ServiceError> {
        self.check_write()?;
        *self.running() = LoaderState {
            sched: Some(sched.to_owned()),
            mode: Some(mode),
        };
        Ok(())
    }

    fn stop(&self) -> Result<(), ServiceError> {
        self.check_write()?;
        *self.running() = LoaderState {
            sched: None,
            mode: None,
        };
        Ok(())
    }
}
