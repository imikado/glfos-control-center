//! Horloge contrôlée par le test ([`FakeClock`]).

use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use glfos_core::contract::Clock;

use crate::calls::lock;

/// Date de départ par défaut : 2026-12-12 12:00:00 UTC.
pub const DEFAULT_EPOCH_SECS: u64 = 1_797_076_800;

#[derive(Debug)]
struct State {
    now: SystemTime,
    step: Duration,
    reads: usize,
}

/// [`Clock`] arrêtée, avancée à la main ([`FakeClock::advance`]) ou d'un pas
/// fixe à chaque lecture ([`FakeClock::auto_advance`]), pour tester une
/// attente (glf-update en cours, §5.9) sans dormir.
#[derive(Debug)]
pub struct FakeClock {
    state: Mutex<State>,
}

impl Default for FakeClock {
    fn default() -> Self {
        FakeClock::at(UNIX_EPOCH + Duration::from_secs(DEFAULT_EPOCH_SECS))
    }
}

impl FakeClock {
    /// Horloge arrêtée à [`DEFAULT_EPOCH_SECS`].
    pub fn new() -> Self {
        FakeClock::default()
    }

    /// Horloge arrêtée à `now`.
    pub fn at(now: SystemTime) -> Self {
        FakeClock {
            state: Mutex::new(State {
                now,
                step: Duration::ZERO,
                reads: 0,
            }),
        }
    }

    /// Avance l'horloge.
    pub fn advance(&self, by: Duration) -> &Self {
        let mut state = lock(&self.state);
        state.now += by;
        self
    }

    /// Place l'horloge à `now`.
    pub fn set(&self, now: SystemTime) -> &Self {
        lock(&self.state).now = now;
        self
    }

    /// Chaque lecture avance ensuite l'horloge de `step`.
    pub fn auto_advance(&self, step: Duration) -> &Self {
        lock(&self.state).step = step;
        self
    }

    /// Nombre de lectures.
    pub fn reads(&self) -> usize {
        lock(&self.state).reads
    }
}

impl Clock for FakeClock {
    fn now(&self) -> SystemTime {
        let mut state = lock(&self.state);
        let now = state.now;
        state.reads += 1;
        let step = state.step;
        state.now += step;
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_and_auto_advance() {
        let clock = FakeClock::new();
        let t0 = clock.now();
        assert_eq!(clock.now(), t0);
        clock.advance(Duration::from_secs(60));
        assert_eq!(clock.now(), t0 + Duration::from_secs(60));
        clock.auto_advance(Duration::from_secs(1));
        let t1 = clock.now();
        assert_eq!(clock.now(), t1 + Duration::from_secs(1));
        assert_eq!(clock.reads(), 5);
        clock.set(UNIX_EPOCH);
        assert_eq!(clock.now(), UNIX_EPOCH);
    }
}
