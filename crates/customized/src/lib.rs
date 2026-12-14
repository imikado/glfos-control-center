//! Lecture et écriture de `customized.nix` et de `glf-customizer-state.nix`
//! (spec §6.4), partagées par Personnalisation, Utilisateurs, À propos et le
//! helper. Propriétaire : IMPL-14. Voir le `README.md` de la crate.
//!
//! - [`catalog`] : catalogue `/etc/glf/customizer/catalog.json` (profils,
//!   bureaux, groupes, applications) ;
//! - [`advanced`] : catalogue du mode avancé `advanced.json` ;
//! - [`accounts`] : validations (nom de machine, comptes) et modèle des
//!   comptes écrits dans `customized.nix` ;
//! - [`state`] : lecture de `customized.nix` (régions) et de l'état durable ;
//! - [`writer`] : contenu des régions et plan d'édition du fichier.

pub mod accounts;
pub mod advanced;
pub mod catalog;
pub mod state;
pub mod writer;

pub use advanced::{AdvancedCatalog, Selection};
pub use catalog::Catalog;
pub use state::{State, StateError};

#[cfg(test)]
mod corpus_tests;
