//! Doublures des ports de `glfos_core::contract` (spec §8.2, « Unitaires du
//! domaine »). Chacune enregistre les appels reçus (`calls()`), pour les
//! assertions, et accepte des pannes scriptées.
//!
//! | Port | Doublure |
//! |---|---|
//! | `FileSystem` | [`MemFs`] (en mémoire) ; sur disque : [`Sandbox`](crate::Sandbox) + adaptateur réel |
//! | `NixEvaluator` | [`ScriptedNix`] |
//! | `NixFormatter` | [`FakeFormatter`] |
//! | `SystemUsers` | [`FakeUsers`] |
//! | `DesktopEnv` | [`FakeDesktop`] |
//! | `UpdateMonitor` | [`FakeUpdateMonitor`] ([`UpdateScenario`]) |
//! | `Clock` | [`FakeClock`] |
//! | `PrivilegedExecutor` | [`FakeExecutor`] |
//!
//! [`TestPorts`](crate::TestPorts) les assemble en un `Ports`.

mod clock;
mod desktop;
mod executor;
mod fs;
mod nix;
mod updates;
mod users;

pub use clock::{FakeClock, DEFAULT_EPOCH_SECS};
pub use desktop::{DesktopCall, FakeDesktop};
pub use executor::{Execution, FakeExecutor};
pub use fs::{FsCall, FsFault, MemFs, Node};
pub use nix::{FakeFormatter, NixCall, ScriptedNix, FAKE_DRV_PATH};
pub use updates::{since_secs, FakeUpdateMonitor, UpdateCall, UpdateScenario};
pub use users::{account, group, FakeUsers, UsersCall};
