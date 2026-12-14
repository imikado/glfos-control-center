//! Fonctionnalité `missing` du panneau `disks` (§4.8) : partitions
//! configurées mais absentes, signalées au chargement, suppression proposée
//! (la suppression elle-même est un cas d'usage de `mounts`, appelé par la
//! page). Sans état ni section de `settings.json` : le résultat se déduit de
//! l'inventaire et des montages courants.
//!
//! - `domain/` : la détection ;
//! - `infrastructure/` : vide.

pub mod domain;
pub mod infrastructure;

use crate::shared::{Disk, MountEntry};
use domain::MissingMount;

/// La fonctionnalité (sans état).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Missing;

impl Missing {
    /// Montages configurés dont le périphérique est absent des disques.
    pub fn detect(&self, configured: &[MountEntry], disks: &[Disk]) -> Vec<MissingMount> {
        domain::detect(configured, disks)
    }
}
