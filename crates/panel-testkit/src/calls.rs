//! Journal des appels reçus par une doublure, pour les assertions.

use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Appels reçus par une doublure, dans l'ordre. Partagé entre threads (les
/// ports sont appelés depuis la `LoadJob`, sur un thread de travail).
pub struct CallLog<T> {
    calls: Mutex<Vec<T>>,
}

impl<T> Default for CallLog<T> {
    fn default() -> Self {
        CallLog {
            calls: Mutex::new(Vec::new()),
        }
    }
}

impl<T: Clone> CallLog<T> {
    /// Journal vide.
    pub fn new() -> Self {
        CallLog::default()
    }

    /// Enregistre un appel.
    pub fn record(&self, call: T) {
        self.lock().push(call);
    }

    /// Copie des appels reçus.
    pub fn all(&self) -> Vec<T> {
        self.lock().clone()
    }

    /// Nombre d'appels reçus.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Vrai si aucun appel.
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// Oublie les appels reçus.
    pub fn clear(&self) {
        self.lock().clear();
    }

    /// Appels qui vérifient `pred`.
    pub fn filter(&self, pred: impl Fn(&T) -> bool) -> Vec<T> {
        self.lock().iter().filter(|c| pred(c)).cloned().collect()
    }

    fn lock(&self) -> MutexGuard<'_, Vec<T>> {
        // Un test qui a paniqué en tenant le verrou ne doit pas masquer les
        // appels déjà enregistrés.
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: fmt::Debug> fmt::Debug for CallLog<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        f.debug_list().entries(calls.iter()).finish()
    }
}

/// Verrou qui survit à un panic dans un autre test (doublures partagées).
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_in_order() {
        let log = CallLog::new();
        assert!(log.is_empty());
        log.record("a");
        log.record("b");
        assert_eq!(log.all(), ["a", "b"]);
        assert_eq!(log.filter(|c| *c == "b"), ["b"]);
        assert_eq!(log.len(), 2);
        assert_eq!(format!("{log:?}"), r#"["a", "b"]"#);
        log.clear();
        assert!(log.is_empty());
    }
}
