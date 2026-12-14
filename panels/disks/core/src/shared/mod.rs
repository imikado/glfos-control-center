//! Partagé entre les fonctionnalités du panneau (§4.8) : les blocs lus par
//! `lsblk` et les montages configurés. Le handler root du formatage
//! réutilise les mêmes types pour tout revérifier en root.

pub mod block;
pub mod mount;
pub mod programs;

pub use block::{parse_lsblk, Block, BlockKind, Disk, LSBLK_COLUMNS};
pub use programs::{lsblk_args, Programs};
pub use mount::{
    by_uuid_path, default_options, is_critical_mount, DeviceRef, MountEntry, CRITICAL_MOUNT_POINTS,
};
