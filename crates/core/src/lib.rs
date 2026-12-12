//! Domaine partagé du GLF OS Control Center (spec §4.1, §4.2).
//!
//! - [`entity`] : plan d'application, protocole interface ↔ helper, chemins
//!   système (IMPL-00, puis INTEG-00) ;
//! - [`contract`] : ports (traits) implémentés par `glfos-system` et par les
//!   doublures de `glfos-panel-testkit` (IMPL-00, puis INTEG-00) ;
//! - [`usecase`] : assemblage du plan, validation globale, `check_wiring`
//!   (IMPL-03).
//!
//! Règle de dépendance : `ui → usecase → domain ← infrastructure`. Cette crate
//! ne dépend d'aucune crate GTK, ne lit aucun fichier et ne lance aucun
//! processus (§4.1) : les E/S passent par les ports de [`contract`].

pub mod contract;
pub mod entity;
pub mod usecase;

pub use contract::{PortError, Ports, RunMode};
pub use entity::{ApplyPlan, ApplyRequest, HelperCommand, HelperExit, PanelPlan, SystemPaths};
