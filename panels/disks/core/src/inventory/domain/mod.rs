//! Domaine de `inventory` : la liste des disques et le port qui la lit,
//! **sans E/S** (§4.1, §4.8).

use crate::shared::Disk;

/// Lecture de l'inventaire des disques. Appelé dans la `LoadJob`, hors du
/// thread GTK.
pub trait BlockSource: Send + Sync {
    /// Disques physiques avec leurs partitions et leurs montages actuels.
    fn read(&self) -> Result<Vec<Disk>, String>;
}
