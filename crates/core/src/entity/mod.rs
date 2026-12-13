//! Entités du socle (spec §4.2) : plan d'application, protocole interface ↔
//! helper, chemins système.
//!
//! Les types du contrat des panneaux (opérations sur fichiers, mode de
//! reconstruction, problèmes…) sont définis dans `glfos-panel-api` et
//! réexportés ici, pour n'avoir qu'une définition.

mod paths;
mod plan;
pub mod protocol;
pub mod state;

pub use paths::{SystemPaths, ENV_GLF_UPDATE, ENV_HELPER, ENV_PKEXEC, ENV_ROOT};
pub use plan::{ApplyPlan, PanelPlan, PlanError, PlanLimits};
pub use protocol::{
    decode_helper_input, encode_helper_input, ApplyRequest, HelperCommand, HelperExit,
    ProtocolError, SecretRecord, PROTOCOL_VERSION,
};
pub use state::{
    DirMode, Journal, JournalFile, JournalState, LastApply, WarningRecord, JOURNAL_VERSION,
    LAST_APPLY_VERSION,
};

pub use glfos_panel_api::{
    Availability, ChangeDescription, ChangeKind, Contribution, Event, ExpectedFile, FileOp,
    Fingerprint, Issue, LogStream, NixosPath, RebuildMode, ResultStatus, Secret, SecretId,
    SecretStore, Severity, ValidationError, WaitReason,
};
