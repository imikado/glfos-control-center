//! Ce que les fonctionnalités se partagent : ce qui a été lu sur le système
//! ([`Inputs`], [`SystemView`]) et l'interprétation des fichiers lus
//! ([`interpret`]).

mod inputs;
mod system;

pub use inputs::{interpret, Inputs, Interpreted, Outcome};
pub use system::SystemView;
