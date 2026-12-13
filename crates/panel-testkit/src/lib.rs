//! Outils de test partagés par tous les panneaux (spec §8.2) : doublures des
//! ports, arborescences `/etc/nixos`, application simulée des opérations,
//! **suite de contrat**, snapshots et stratégies `proptest`.
//!
//! | Module | Contenu |
//! |---|---|
//! | [`doubles`] | `MemFs`, `ScriptedNix`, `FakeUsers`, `FakeDesktop`, `FakeUpdateMonitor`, `FakeClock`, `FakeExecutor` (chacune enregistre ses appels) |
//! | [`TestPorts`] | toutes les doublures assemblées en un `Ports` |
//! | [`NixosTree`], [`tree::hand_edit`] | installation fraîche, anciennes applications (corpus), système migré, modifications à la main |
//! | [`Sandbox`] | racine temporaire sur disque (`GLFOS_CC_ROOT`) |
//! | [`apply`] | application simulée des `FileOp` (état attendu vérifié) |
//! | [`contract`], [`contract_suite!`] | suite de contrat, exécutée sur chaque panneau du registre |
//! | [`snapshot`], [`assert_nix_snapshot!`] | réglages `insta` communs, comparaison avec les anciennes applications |
//! | [`strategies`] | stratégies `proptest` (chemins, noms, chaînes à échapper) |
//! | [`corpus`] | accès à `tests/corpus/` (TEST-00) |
//!
//! Mode d'emploi : `crates/panel-testkit/README.md`.
//!
//! Crate de test : un panic y est un échec de test. Les `unwrap`/`expect`
//! restent interdits hors des tests (lints du workspace) ; les invariants
//! utilisent `unwrap_or_else(|e| panic!(…))` avec leur justification.

pub mod apply;
pub mod calls;
pub mod contract;
pub mod corpus;
pub mod doubles;
mod ports;
mod sandbox;
pub mod snapshot;
pub mod strategies;
pub mod tree;

pub use apply::{apply_ops, ApplyError};
pub use calls::CallLog;
pub use contract::{Check, ContractSuite, Outcome, Report};
pub use ports::{TestPorts, MEM_ROOT};
pub use sandbox::Sandbox;
pub use tree::NixosTree;

/// Réexportée pour [`assert_nix_snapshot!`] et les tests des panneaux.
pub use insta;
/// Réexportée pour les tests de propriétés des panneaux.
pub use proptest;
