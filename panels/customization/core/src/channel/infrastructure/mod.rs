//! Infrastructure de la fonctionnalité `channel` : aucun adaptateur propre.
//! `flake.nix` est lu par `crate::files` ; le canal en est déduit par
//! `glfos_nix::flake::channel` et réécrit par `rewrite_channel` (inputs
//! `glf.url` et `glf-channels.url`, idempotent, schéma vérifié).
