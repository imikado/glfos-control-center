//! glf-update factice vu par le Control Center ([`FakeUpdateMonitor`], §5.9).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use glfos_core::contract::{LastRebuild, PortError, RunningUpdate, UpdateMonitor, UpdateStatus};

use crate::calls::{lock, CallLog};
use crate::doubles::clock::DEFAULT_EPOCH_SECS;

/// Un appel reçu par [`FakeUpdateMonitor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateCall {
    /// `lock_held()`.
    LockHeld,
    /// `status()`.
    Status,
}

/// Scénarios courants (spec §5.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateScenario {
    /// Aucune mise à jour en cours ; la dernière a réussi.
    Idle,
    /// Mise à jour automatique en cours (`glfos-update.service` actif).
    RunningAutomatic,
    /// glf-update lancé à la main (verrou tenu, service inactif).
    RunningManual,
    /// Dernière mise à jour terminée en échec.
    FinishedWithFailure,
    /// Jamais lancée (pas de fichier d'état).
    NeverRun,
    /// Détection impossible (`/proc/locks` illisible).
    Unreadable,
}

impl UpdateScenario {
    /// État correspondant (`Err` pour [`UpdateScenario::Unreadable`]).
    pub fn status(&self) -> Result<UpdateStatus, PortError> {
        let base = UNIX_EPOCH + Duration::from_secs(DEFAULT_EPOCH_SECS);
        let next = Some(base + Duration::from_secs(6 * 3600));
        Ok(match self {
            UpdateScenario::Idle => UpdateStatus {
                running: None,
                next_automatic: next,
                last_result: Some(LastRebuild::Success),
            },
            UpdateScenario::RunningAutomatic => UpdateStatus {
                running: Some(RunningUpdate {
                    automatic: true,
                    since: Some(base - Duration::from_secs(300)),
                    progress: vec!["building the system configuration...".into()],
                }),
                next_automatic: None,
                last_result: Some(LastRebuild::Success),
            },
            UpdateScenario::RunningManual => UpdateStatus {
                running: Some(RunningUpdate {
                    automatic: false,
                    since: None,
                    progress: vec![],
                }),
                next_automatic: next,
                last_result: Some(LastRebuild::Success),
            },
            UpdateScenario::FinishedWithFailure => UpdateStatus {
                running: None,
                next_automatic: next,
                last_result: Some(LastRebuild::Failure("failed".into())),
            },
            UpdateScenario::NeverRun => UpdateStatus::default(),
            UpdateScenario::Unreadable => {
                return Err(PortError::Io {
                    path: "/proc/locks".into(),
                    message: "permission denied".into(),
                })
            }
        })
    }
}

/// [`UpdateMonitor`] scripté. Chaque appel consomme l'état suivant de la
/// file ; le dernier état est ensuite répété. On simule ainsi « mise à jour
/// en cours, puis terminée » :
///
/// ```
/// use glfos_core::contract::UpdateMonitor;
/// use glfos_panel_testkit::doubles::{FakeUpdateMonitor, UpdateScenario};
///
/// let m = FakeUpdateMonitor::sequence([
///     UpdateScenario::RunningAutomatic,
///     UpdateScenario::RunningAutomatic,
///     UpdateScenario::Idle,
/// ]);
/// assert!(m.lock_held().unwrap());
/// assert!(m.lock_held().unwrap());
/// assert!(!m.lock_held().unwrap());
/// assert!(!m.lock_held().unwrap());
/// ```
#[derive(Debug)]
pub struct FakeUpdateMonitor {
    states: Mutex<VecDeque<Result<UpdateStatus, PortError>>>,
    calls: CallLog<UpdateCall>,
}

impl Default for FakeUpdateMonitor {
    fn default() -> Self {
        FakeUpdateMonitor::new(UpdateScenario::Idle)
    }
}

impl FakeUpdateMonitor {
    /// Toujours le même scénario.
    pub fn new(scenario: UpdateScenario) -> Self {
        FakeUpdateMonitor::sequence([scenario])
    }

    /// Suite de scénarios, un par appel ; le dernier est répété.
    pub fn sequence(scenarios: impl IntoIterator<Item = UpdateScenario>) -> Self {
        FakeUpdateMonitor::from_statuses(scenarios.into_iter().map(|s| s.status()))
    }

    /// Suite d'états arbitraires, un par appel ; le dernier est répété.
    pub fn from_statuses(
        statuses: impl IntoIterator<Item = Result<UpdateStatus, PortError>>,
    ) -> Self {
        let mut states: VecDeque<_> = statuses.into_iter().collect();
        if states.is_empty() {
            states.push_back(UpdateScenario::Idle.status());
        }
        FakeUpdateMonitor {
            states: Mutex::new(states),
            calls: CallLog::new(),
        }
    }

    /// Journal des appels.
    pub fn calls(&self) -> &CallLog<UpdateCall> {
        &self.calls
    }

    /// Ajoute des états en fin de file.
    pub fn then(&self, scenario: UpdateScenario) -> &Self {
        lock(&self.states).push_back(scenario.status());
        self
    }

    fn next(&self) -> Result<UpdateStatus, PortError> {
        let mut states = lock(&self.states);
        if states.len() > 1 {
            states
                .pop_front()
                .unwrap_or_else(|| UpdateScenario::Idle.status())
        } else {
            states
                .front()
                .cloned()
                .unwrap_or_else(|| UpdateScenario::Idle.status())
        }
    }
}

impl UpdateMonitor for FakeUpdateMonitor {
    fn lock_held(&self) -> Result<bool, PortError> {
        self.calls.record(UpdateCall::LockHeld);
        self.next().map(|s| s.running.is_some())
    }

    fn status(&self) -> Result<UpdateStatus, PortError> {
        self.calls.record(UpdateCall::Status);
        self.next()
    }
}

/// Début d'une mise à jour, en secondes depuis l'époque Unix (événement
/// `waiting`), s'il est connu.
pub fn since_secs(status: &UpdateStatus) -> Option<u64> {
    status
        .running
        .as_ref()?
        .since?
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenarios() {
        assert!(UpdateScenario::Idle.status().unwrap().running.is_none());
        let auto = UpdateScenario::RunningAutomatic.status().unwrap();
        assert!(auto.running.as_ref().unwrap().automatic);
        assert_eq!(since_secs(&auto), Some(DEFAULT_EPOCH_SECS - 300));
        assert!(
            !UpdateScenario::RunningManual
                .status()
                .unwrap()
                .running
                .unwrap()
                .automatic
        );
        assert_eq!(
            UpdateScenario::FinishedWithFailure
                .status()
                .unwrap()
                .last_result,
            Some(LastRebuild::Failure("failed".into()))
        );
        assert_eq!(
            UpdateScenario::NeverRun.status().unwrap(),
            UpdateStatus::default()
        );
        assert!(UpdateScenario::Unreadable.status().is_err());
    }

    #[test]
    fn sequence_repeats_last() {
        let m = FakeUpdateMonitor::new(UpdateScenario::Unreadable);
        assert!(m.lock_held().is_err());
        m.then(UpdateScenario::RunningManual);
        assert!(m.lock_held().is_err());
        assert!(m.status().unwrap().running.is_some());
        assert!(m.status().unwrap().running.is_some());
        assert_eq!(m.calls().len(), 4);
        let empty = FakeUpdateMonitor::from_statuses([]);
        assert!(!empty.lock_held().unwrap());
    }
}
