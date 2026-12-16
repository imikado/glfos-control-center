//! Bibliothèque Nix du GLF OS Control Center (spec §4.5, §4.6).
//!
//! Utilisée par tous les panneaux et par le helper pour **lire**, **générer**
//! et **modifier** des fichiers Nix sans jamais casser la configuration de
//! l'utilisateur. Aucune fonction de cette crate ne fait d'E/S : elles
//! travaillent sur des `&str` et renvoient le nouveau contenu ; la lecture,
//! l'écriture atomique et l'appel de `nix-instantiate` passent par les ports
//! de `glfos_core::contract` ([`NixEvaluator`](glfos_core::contract::NixEvaluator),
//! [`NixFormatter`](glfos_core::contract::NixFormatter)).
//!
//! | Module | Rôle |
//! |---|---|
//! | [`builder`] | constructeur typé d'expressions Nix, sortie déterministe |
//! | [`header`] | en-tête des fichiers générés (`# glfos-control-center: panel=… version=…`) |
//! | [`fingerprint`] | empreintes SHA-256 et format `generated` de `settings.json` |
//! | [`syntax`] | arbre syntaxique (`rnix`), corps d'un module, lecture de littéraux |
//! | [`imports`] | import `./GLF-Apps` dans `customConfig/default.nix`, retrait des anciens imports |
//! | [`regions`] | régions balisées de `customized.nix` (marqueurs de glf-customizer) |
//! | [`flake`] | `GLF-FLAKE-SCHEMA`, `nixosConfigurations.<nom>`, changement de canal |
//! | [`blocks`] | blocs `fileSystems."<point>"` de `hardware-configuration.nix` |
//! | [`statekeys`] | clés de `glf-customizer-state.nix` (`FileOp::EditKeys`) |
//! | [`editor`] | adaptateur `NixEditor` de `glfos-core` (interface et helper) |
//! | [`validate`] | vérification syntaxique (`rnix`, puis `nix-instantiate --parse` via le port) |
//!
//! Toutes les modifications de fichiers existants conservent **à l'octet
//! près** ce qu'elles ne touchent pas, et sont idempotentes.

pub mod blocks;
pub mod builder;
pub mod editor;
pub mod fingerprint;
pub mod flake;
pub mod header;
pub mod imports;
pub mod regions;
pub mod statekeys;
pub mod syntax;
pub mod validate;

mod text;

/// Le parseur utilisé par [`syntax`], réexporté pour que les lecteurs des
/// panneaux utilisent la même version (`glfos_nix::rnix::ast::…`).
pub use rnix;

pub use builder::{AttrSet, BuildError, Expr, NixFile};
pub use editor::GlfosNixEditor;
pub use fingerprint::{FingerprintCheck, Generated, SettingsError, SettingsFile, GENERATOR};
pub use header::Header;
pub use syntax::{Literal, NixDocument, SyntaxError};
