//! Cas d'usage du socle (spec §4.6, §5.1, §5.8) : assemblage du plan
//! d'application, validation globale, `GLF-Apps/default.nix`, import
//! `./GLF-Apps`, collecte des migrations, `check_wiring`.
//!
//! Déroulé côté interface (§5.1, étapes 1 à 3), hors du thread GTK pour les
//! lectures :
//!
//! ```text
//! let wiring = read_wiring(fs, paths, &descriptors)?;          // E/S (thread de travail)
//! let report = check_wiring(&wiring, editor, fs, paths);       // au lancement et avant d'appliquer
//! let submissions = collect(backends, &excluded)?;             // validate() + contribution() + migrations
//! let plan = assemble(submissions, &descriptors, &wiring, editor)?;
//! validate_plan(&plan.plan, &Whitelist::new(&descriptors), nix)?;   // nix-instantiate --parse
//! executor.execute(&plan.request(), &plan.secrets, options, sink)
//! ```
//!
//! Le helper réutilise [`Whitelist`], [`check_consistency`], [`index_modules`]
//! et [`check_content`] pour sa revalidation (§5.2).

mod assemble;
mod editor;
mod validate;
mod whitelist;
mod wiring;

pub use assemble::{
    assemble, check_consistency, collect, collect_panel, plan_panels, AssembleError, AssembledPlan,
    InconsistentPlan, MigrationChoices, PanelFailure, PanelSubmission,
};
pub use editor::NixEditor;
pub use validate::{check_content, validate_plan, PlanProblem};
pub use whitelist::{
    legacy_import, NotAllowed, Whitelist, CONFIGURATION_NIX, CUSTOMIZED_NIX, CUSTOMIZER_STATE,
    CUSTOM_CONFIG_DEFAULT, CUSTOM_CONFIG_IMPORT, FLAKE_NIX, GLF_APPS_IMPORT, GLF_APPS_INDEX,
    HARDWARE_CONFIGURATION, STAGED_FILES,
};
pub use wiring::{
    check_privileges, check_wiring, glf_apps_import_status, index_modules, managed_modules,
    privilege_messages, read_wiring, wiring_ops, ImportStatus, ReadFile, WiringError, WiringReport,
    WiringState, MANUAL_IMPORT_LINE,
};
