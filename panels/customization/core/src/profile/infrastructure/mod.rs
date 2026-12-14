//! Infrastructure de la fonctionnalité `profile` : aucun adaptateur propre.
//! Le profil vient de `glf-customizer-state.nix`, de `customized.nix` ou de
//! `configuration.nix` (édition choisie à l'installation), lus par
//! `crate::files` à travers le port `FileSystem` et interprétés par
//! `crate::shared`.
