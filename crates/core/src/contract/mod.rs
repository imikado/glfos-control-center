//! Ports du domaine (spec §4.1, §4.2) : traits implémentés par les adaptateurs
//! de `glfos-system` (IMPL-02) et par les doublures de `glfos-panel-testkit`
//! (TEST-01).
//!
//! Tous les ports sont `Send + Sync` : ils sont partagés (`Arc`) entre le
//! thread GTK et les threads de travail. **Toutes leurs méthodes peuvent
//! bloquer** : elles ne s'appellent jamais depuis le thread GTK, seulement
//! depuis une `LoadJob`, un `gio::spawn_blocking` ou le helper (§7).

mod clock;
mod desktop;
mod error;
mod executor;
mod fs;
mod nix;
mod ports;
mod unimplemented;
mod updates;
mod users;

pub use clock::Clock;
pub use desktop::{Desktop, DesktopEnv};
pub use error::PortError;
pub use executor::{ExecutionOptions, ExecutionOutcome, PrivilegedExecutor};
pub use fs::{FileInfo, FileKind, FileSystem};
pub use nix::{NixEvaluator, NixFormatter};
pub use ports::{Ports, RunMode};
pub use unimplemented::Unimplemented;
pub use updates::{LastRebuild, RunningUpdate, UpdateMonitor, UpdateStatus};
pub use users::{SystemUsers, UserAccount, UserGroup};
