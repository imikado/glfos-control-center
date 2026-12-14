//! Fonctionnalité `inventory` du panneau `disks` (§4.8) : les disques et
//! partitions du système, lus par `lsblk --json`. Lecture seule : cette
//! fonctionnalité n'a pas de section dans `settings.json`.
//!
//! - `domain/` : le port `BlockSource` ;
//! - `infrastructure/` : `lsblk` (système), texte fixé (démo, tests).

pub mod domain;
pub mod infrastructure;

use crate::shared::{Block, Disk};

/// État de la fonctionnalité : les disques tels que lus au chargement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inventory {
    disks: Option<Vec<Disk>>,
}

impl Inventory {
    /// Intègre une lecture (`None` : inventaire oublié).
    pub fn set(&mut self, disks: Option<Vec<Disk>>) {
        self.disks = disks;
    }

    /// Disques lus (vide tant que rien n'est chargé).
    pub fn disks(&self) -> &[Disk] {
        self.disks.as_deref().unwrap_or(&[])
    }

    /// Le disque de ce chemin (`/dev/sdb`).
    pub fn disk(&self, path: &str) -> Option<&Disk> {
        self.disks().iter().find(|d| d.path == path)
    }

    /// Tous les volumes montables de tous les disques.
    pub fn volumes(&self) -> Vec<&Block> {
        self.disks().iter().flat_map(Block::volumes).collect()
    }

    /// Le volume dont l'UUID est `uuid` (sans tenir compte de la casse).
    pub fn volume_by_uuid(&self, uuid: &str) -> Option<&Block> {
        self.volumes().into_iter().find(|v| {
            v.uuid
                .as_deref()
                .is_some_and(|u| u.eq_ignore_ascii_case(uuid))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::BlockSource;
    use infrastructure::StaticSource;

    #[test]
    fn lookups() {
        let json = r#"{"blockdevices":[{"name":"sdb","path":"/dev/sdb","type":"disk","size":1,"children":[
          {"name":"sdb1","type":"part","size":1,"fstype":"ext4","uuid":"AbC"}]}]}"#;
        let mut inv = Inventory::default();
        assert!(inv.disks().is_empty());
        inv.set(Some(StaticSource(json.into()).read().unwrap()));
        assert!(inv.disk("/dev/sdb").is_some());
        assert_eq!(inv.volume_by_uuid("abc").unwrap().path, "/dev/sdb1");
        assert!(inv.volume_by_uuid("zzz").is_none());
    }
}
