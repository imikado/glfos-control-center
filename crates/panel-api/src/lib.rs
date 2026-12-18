//! Contrat des panneaux du GLF OS Control Center (« SDK » des panneaux).
//!
//! Avec `glfos-panel-view` (sa partie GTK), cette crate est la **seule
//! interface** entre un panneau et le reste de l'application (spec §4.3, §4.7
//! « Stabilité du contrat »). Elle ne dépend d'aucune crate GTK et n'a
//! **aucune feature** : voir « Pourquoi deux crates » ci-dessous.
//!
//! | Élément | Rôle | Spec |
//! |---|---|---|
//! | [`PanelDescriptor`] | métadonnées statiques (barre latérale, recherche, liste blanche) | §4.3 |
//! | [`PanelBackend`] | métier du panneau, sans GTK, chargement asynchrone | §4.3 |
//! | `glfos_panel_view::PanelView` | pages GTK du panneau (autre crate) | §4.3 |
//! | [`PrivilegedHandler`], [`PrivilegedAction`] | actions root, exécutées par le helper | §4.3, §5.2 |
//! | [`Migration`] | reprise des anciens formats | §4.6, §4.7 |
//! | [`Contribution`], [`FileOp`], [`RebuildMode`] | ce qu'un panneau demande d'appliquer | §4.4, §5.4 |
//! | [`Event`], [`EventSink`] | événements JSON Lines du helper | §5.3 |
//!
//! Une crate `core` de panneau expose en plus, par convention vérifiée à la
//! compilation par la macro `glfos_panels!` de `glfos-registry` (§4.7) :
//!
//! ```text
//! pub fn descriptor() -> &'static PanelDescriptor;
//! pub type Backend = …;                                  // impl PanelBackend + 'static
//! pub fn backend(ports: &glfos_core::contract::Ports) -> Backend;
//! pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>>;
//! ```
//!
//! et sa crate `ui` :
//!
//! ```text
//! pub fn view(backend: Rc<RefCell<core::Backend>>) -> Box<dyn PanelView>;
//! ```
//!
//! ## Pourquoi deux crates (`glfos-panel-api` et `glfos-panel-view`)
//!
//! La spec (§4.3) place `PanelView` derrière une feature `gtk` de cette crate.
//! Or Cargo unifie les features dans un même build (`cargo build --workspace`,
//! `buildRustPackage`) : constaté à la vague 0, le helper était alors lié à
//! `libgtk-4` et `libadwaita-1` (`readelf -d`), ce que §4.2 et §5.2 interdisent.
//! La partie GTK du contrat vit donc dans `glfos-panel-view`
//! (`crates/panel-api/view/`), et `views()` dans `glfos-registry-views`
//! (`crates/registry/views/`).

mod backend;
mod change;
mod contribution;
mod descriptor;
mod error;
mod event;
mod fingerprint;
mod migration;
mod path;
mod privileged;
mod secret;
mod status;

pub use backend::{LoadJob, Loaded, PanelBackend};
pub use change::{render_template, ChangeDescription, ChangeKind, ValidationError};
pub use contribution::{Contribution, FileOp, KeyValue, RebuildMode, StateSection};
pub use descriptor::{is_valid_panel_id, PanelDescriptor, PanelGroup, GLF_APPS_DIR};
pub use error::{ActionError, PanelError, Refusal};
pub use event::{Event, EventSink, LogStream, ResultStatus, VecEventSink, WaitReason};
pub use fingerprint::{ExpectedFile, Fingerprint, FingerprintError};
pub use migration::{Migration, MigrationItem};
pub use path::{NixosPath, NixosPathError, MAX_NIXOS_PATH_LEN};
pub use privileged::{CommandOutput, Phase, PrivilegedAction, PrivilegedHandler, RootSystem};
pub use secret::{Secret, SecretId, SecretStore};
pub use status::{Availability, Issue, Severity};

/// Version du contrat `panel-api`. Incrémentée à chaque changement incompatible
/// (documenté dans `CHANGELOG.md`, spec §4.7 « Stabilité du contrat »).
pub const PANEL_API_VERSION: u32 = 1;

/// Réexportée pour que les panneaux n'aient pas à déclarer `serde_json`
/// uniquement pour [`Contribution::actions`] et [`PrivilegedHandler::parse`].
pub use serde_json;

/// Réexportée : les panneaux manipulent des [`SecretString`](secrecy::SecretString).
pub use secrecy;
