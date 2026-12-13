//! Fonctionnalité `boot` du panneau `scheduler` (§4.8) : ordonnanceur relancé
//! au démarrage. Réglage **immédiat** (§3.3, §5.6) : le fichier
//! `/var/lib/glf-scx/config.toml` est écrit par les actions `SetBootScheduler`
//! et `ClearBootScheduler` du helper, jamais par la contribution du panneau.
//!
//! - `domain/` : port `BootStore`, requêtes du helper, **sans E/S** ;
//! - `infrastructure/` : adaptateurs du port (helper, mémoire pour `--demo`).

pub mod domain;
pub mod infrastructure;

use std::sync::Arc;

use crate::shared::BootChoice;
use domain::{BootRead, BootStore, StoreError};

/// Résultat d'un enregistrement ou d'un effacement : l'issue de l'action et
/// le fichier relu juste après.
#[derive(Debug)]
pub struct BootOutcome {
    /// Issue de l'action.
    pub result: Result<(), StoreError>,
    /// Fichier relu après l'action.
    pub read: BootRead,
}

/// État de la fonctionnalité.
pub struct Boot {
    store: Arc<dyn BootStore>,
    choice: Option<BootChoice>,
    /// Le fichier existe mais n'est pas de glf-scx (autre format) : il serait
    /// remplacé par un enregistrement.
    foreign: bool,
}

impl std::fmt::Debug for Boot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Boot")
            .field("choice", &self.choice)
            .field("foreign", &self.foreign)
            .finish_non_exhaustive()
    }
}

impl Boot {
    /// Fonctionnalité sans choix lu, qui passe par `store`.
    pub fn new(store: Arc<dyn BootStore>) -> Self {
        Boot {
            store,
            choice: None,
            foreign: false,
        }
    }

    /// Port, pour les tâches de lecture (hors du thread GTK).
    pub fn store(&self) -> Arc<dyn BootStore> {
        Arc::clone(&self.store)
    }

    /// Choix de démarrage enregistré.
    pub fn choice(&self) -> Option<&BootChoice> {
        self.choice.as_ref()
    }

    /// Le fichier existe mais n'est pas un choix de glf-scx.
    pub fn is_foreign(&self) -> bool {
        self.foreign
    }

    /// Intègre le contenu relu du fichier.
    pub fn load(&mut self, content: Option<&str>) {
        self.choice = content.and_then(BootChoice::parse);
        self.foreign = content.is_some() && self.choice.is_none();
    }

    /// Oublie l'état chargé.
    pub fn unload(&mut self) {
        self.choice = None;
        self.foreign = false;
    }

    /// Tâche : enregistre ce choix puis relit le fichier.
    pub fn set_job(&self, choice: BootChoice) -> Box<dyn FnOnce() -> BootOutcome + Send> {
        let store = self.store();
        Box::new(move || {
            let result = store.set(&choice);
            BootOutcome {
                result,
                read: store.read(),
            }
        })
    }

    /// Tâche : revient au défaut puis relit le fichier.
    pub fn clear_job(&self) -> Box<dyn FnOnce() -> BootOutcome + Send> {
        let store = self.store();
        Box::new(move || {
            let result = store.clear();
            BootOutcome {
                result,
                read: store.read(),
            }
        })
    }

    /// Intègre le fichier relu par une tâche ; renvoie l'erreur de l'action.
    pub fn apply(&mut self, outcome: BootOutcome) -> Result<(), StoreError> {
        if let Ok(content) = &outcome.read {
            self.load(content.as_deref());
        }
        outcome.result
    }
}
