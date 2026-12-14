//! Ce que les fonctionnalités se partagent : ce qui a été lu sur le système
//! ([`Inputs`]) et l'interprétation des fichiers lus ([`interpret`]).

mod inputs;

pub use inputs::{interpret, Inputs, Interpreted, Outcome};
