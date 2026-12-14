//! Ce que les fonctionnalités se partagent : ce qui a été lu sur le système
//! ([`Inputs`], [`Facts`]) et l'interprétation des fichiers lus
//! ([`interpret`]).

mod facts;
mod inputs;

pub use facts::{Facts, Reading};
pub use inputs::{interpret, Inputs, Interpreted};
