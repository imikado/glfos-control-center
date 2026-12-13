//! `Debug` facultatif d'un backend, pour la macro
//! [`contract_suite!`](crate::contract_suite) (« spécialisation par
//! auto-référence ») : si le type concret implémente `Debug`, la suite
//! vérifie aussi qu'aucun secret n'apparaît dans son `Debug`.
//!
//! ```
//! use glfos_panel_testkit::contract::probe::{DebugProbe, ViaDebug, ViaNothing};
//!
//! struct Opaque;
//! assert_eq!((&DebugProbe(&42)).debug_string(), Some("42".to_owned()));
//! assert_eq!((&DebugProbe(&Opaque)).debug_string(), None);
//! ```

use std::fmt::Debug;

/// Enveloppe d'une référence dont on veut le `Debug`, s'il existe.
pub struct DebugProbe<'a, T>(pub &'a T);

/// Choisi quand `T: Debug`.
pub trait ViaDebug {
    /// `Some(format!("{:?}", valeur))`.
    fn debug_string(&self) -> Option<String>;
}

impl<T: Debug> ViaDebug for DebugProbe<'_, T> {
    fn debug_string(&self) -> Option<String> {
        Some(format!("{:?}", self.0))
    }
}

/// Repli quand `T` n'implémente pas `Debug`.
pub trait ViaNothing {
    /// `None`.
    fn debug_string(&self) -> Option<String>;
}

impl<T> ViaNothing for &DebugProbe<'_, T> {
    fn debug_string(&self) -> Option<String> {
        None
    }
}
