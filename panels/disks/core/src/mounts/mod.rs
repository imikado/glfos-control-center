//! Fonctionnalité `mounts` du panneau `disks` (§4.8) : points de montage
//! d'une partition (ajout, modification, suppression, plusieurs par
//! partition, défaut `/media/…`), options selon le système de fichiers,
//! partitions critiques non modifiables.
//!
//! - `domain/` : réglages, validation, suggestion du point de montage ;
//! - `infrastructure/` : vide, tout passe par `settings.json` et `disks.nix`.

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::{Block, MountEntry};
use domain::MountsSettings;

/// Section de `settings.json` de la fonctionnalité.
pub const SECTION: &str = "mounts";

/// État de la fonctionnalité : montages chargés et montages courants
/// (`None` tant que le panneau n'est pas chargé, ou s'il est en `Degraded`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mounts {
    loaded: Option<MountsSettings>,
    current: Option<MountsSettings>,
}

impl Mounts {
    /// Montages courants.
    pub fn items(&self) -> &[MountEntry] {
        self.current.as_ref().map_or(&[], |s| s.items.as_slice())
    }

    /// Vrai si cette entrée est ajoutée ou modifiée depuis le chargement
    /// (absente des montages déjà enregistrés, ou différente).
    pub fn is_pending(&self, entry: &MountEntry) -> bool {
        self.loaded
            .as_ref()
            .is_none_or(|l| !l.items.iter().any(|o| o == entry))
    }

    /// Montages courants d'un périphérique (même `device`).
    pub fn for_device<'a>(
        &'a self,
        device: &'a str,
    ) -> impl Iterator<Item = (usize, &'a MountEntry)> {
        self.items()
            .iter()
            .enumerate()
            .filter(move |(_, m)| m.device == device)
    }

    /// Point de montage proposé pour ce volume.
    pub fn suggest(&self, volume: &Block) -> String {
        domain::suggest_mount_point(volume, self.items())
    }

    /// Cas d'usage : monte un volume en `mount_point`, avec les options de
    /// son système de fichiers. Refusé pour un volume système ou sans UUID.
    pub fn add(&mut self, volume: &Block, mount_point: &str) -> Result<usize, ValidationError> {
        let Some(current) = &mut self.current else {
            return Err(ValidationError::new("The disks are not loaded"));
        };
        if volume.holds_critical_mount() {
            return Err(ValidationError::new(
                "This partition is used by the system and cannot be changed",
            ));
        }
        let entry = MountEntry::new(volume, mount_point).ok_or_else(|| {
            ValidationError::new("This partition has no UUID and cannot be mounted by name")
        })?;
        domain::validate_entry(&entry, &current.items)?;
        current.items.push(entry);
        Ok(current.items.len() - 1)
    }

    /// Cas d'usage : ajoute une entrée déjà construite (reprise).
    pub fn add_entry(&mut self, entry: MountEntry) -> Result<usize, ValidationError> {
        let Some(current) = &mut self.current else {
            return Err(ValidationError::new("The disks are not loaded"));
        };
        domain::validate_entry(&entry, &current.items)?;
        current.items.push(entry);
        Ok(current.items.len() - 1)
    }

    /// Cas d'usage : change le point de montage de l'entrée `index`. Les
    /// options sont recalculées seulement si elles étaient celles par défaut.
    pub fn set_mount_point(
        &mut self,
        index: usize,
        mount_point: &str,
    ) -> Result<(), ValidationError> {
        let Some(current) = &mut self.current else {
            return Err(ValidationError::new("The disks are not loaded"));
        };
        let Some(old) = current.items.get(index).cloned() else {
            return Err(ValidationError::new("The mount does not exist"));
        };
        let mut new = old.clone();
        new.mount_point = mount_point.to_owned();
        if old.options == crate::shared::default_options(&old.fs_type, &old.mount_point) {
            new.options = crate::shared::default_options(&new.fs_type, mount_point);
        }
        let others: Vec<MountEntry> = current
            .items
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, e)| e.clone())
            .collect();
        domain::validate_entry(&new, &others)?;
        current.items[index] = new;
        Ok(())
    }

    /// Cas d'usage : supprime l'entrée `index`.
    pub fn remove(&mut self, index: usize) -> Option<MountEntry> {
        let current = self.current.as_mut()?;
        (index < current.items.len()).then(|| current.items.remove(index))
    }

    /// Cas d'usage : supprime les entrées de ces points de montage (partitions
    /// absentes). Renvoie le nombre d'entrées retirées.
    pub fn remove_points(&mut self, mount_points: &[String]) -> usize {
        let Some(current) = &mut self.current else {
            return 0;
        };
        let before = current.items.len();
        current
            .items
            .retain(|m| !mount_points.contains(&m.mount_point));
        before - current.items.len()
    }
}

impl crate::Feature for Mounts {
    fn name(&self) -> &'static str {
        SECTION
    }

    fn load(&mut self, section: Option<&serde_json::Value>) -> Result<(), String> {
        let settings = match section {
            None => MountsSettings::default(),
            Some(value) => serde_json::from_value(value.clone()).map_err(|e| e.to_string())?,
        };
        self.loaded = Some(settings.clone());
        self.current = Some(settings);
        Ok(())
    }

    fn unload(&mut self) {
        *self = Self::default();
    }

    fn save(&self) -> Result<serde_json::Value, String> {
        let settings = self.current.clone().unwrap_or_default();
        serde_json::to_value(settings).map_err(|e| e.to_string())
    }

    fn has_pending_changes(&self) -> bool {
        self.current != self.loaded
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let (Some(loaded), Some(current)) = (&self.loaded, &self.current) else {
            return vec![];
        };
        let mut out = Vec::new();
        let change = |kind, template: &'static str, args: &[&str]| {
            ChangeDescription::templated(kind, template, args.iter().copied()).in_feature(SECTION)
        };
        for new in &current.items {
            match loaded
                .items
                .iter()
                .find(|o| o.mount_point == new.mount_point)
            {
                None => out.push(change(
                    ChangeKind::Added,
                    "Mount {0} on {1}",
                    &[new.device.as_ref(), new.mount_point.as_ref()],
                )),
                Some(old) if old != new => out.push(change(
                    ChangeKind::Modified,
                    "Change the mount on {0}",
                    &[new.mount_point.as_ref()],
                )),
                Some(_) => {}
            }
        }
        for old in &loaded.items {
            if !current
                .items
                .iter()
                .any(|n| n.mount_point == old.mount_point)
            {
                out.push(change(
                    ChangeKind::Removed,
                    "Stop mounting {0} on {1}",
                    &[old.device.as_ref(), old.mount_point.as_ref()],
                ));
            }
        }
        out
    }

    fn validate(&self) -> Vec<ValidationError> {
        self.current
            .as_ref()
            .map(domain::validate)
            .unwrap_or_default()
    }

    fn discard(&mut self) {
        self.current = self.loaded.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::parse_lsblk;
    use crate::Feature;

    const JSON: &str = r#"{"blockdevices":[{"name":"sdb","type":"disk","size":1,"children":[
      {"name":"sdb1","type":"part","size":1,"fstype":"btrfs","uuid":"u1","label":"Data"},
      {"name":"sdb2","type":"part","size":1,"fstype":"ext4"},
      {"name":"sdb3","type":"part","size":1,"fstype":"ext4","uuid":"u3","mountpoints":["/"]}]}]}"#;

    #[test]
    fn add_edit_remove_discard() {
        let disks = parse_lsblk(JSON).unwrap();
        let mut mounts = Mounts::default();
        mounts.load(None).unwrap();
        let vol = &disks[0].children[0];
        let i = mounts.add(vol, &mounts.suggest(vol)).unwrap();
        assert_eq!(mounts.items()[i].mount_point, "/media/Data");
        assert!(mounts.items()[i]
            .options
            .contains(&"compress=zstd".to_owned()));
        assert!(mounts.has_pending_changes());
        assert_eq!(mounts.pending_summary().len(), 1);
        // Plusieurs points par partition.
        assert!(mounts.add(vol, "/srv/data").is_ok());
        assert!(mounts.add(vol, "/srv/data").is_err());
        mounts.set_mount_point(0, "/media/jeux").unwrap();
        assert_eq!(mounts.for_device("/dev/disk/by-uuid/u1").count(), 2);
        assert!(mounts.set_mount_point(0, "/srv/data").is_err());
        assert!(mounts.validate().is_empty());
        mounts.remove(1);
        let saved = mounts.save().unwrap();
        mounts.discard();
        assert!(!mounts.has_pending_changes());
        assert!(mounts.items().is_empty());
        let mut again = Mounts::default();
        again.load(Some(&saved)).unwrap();
        assert_eq!(again.items().len(), 1);
    }

    /// BUG-QA-01-003 : un montage déjà enregistré n'est pas « en attente ».
    #[test]
    fn only_new_or_changed_mounts_are_pending() {
        let disks = parse_lsblk(JSON).unwrap();
        let mut mounts = Mounts::default();
        mounts
            .load(Some(&serde_json::json!({"items":[{"device":"/dev/disk/by-uuid/u1","mount_point":"/media/Data","fs_type":"btrfs","options":["defaults"]}]})))
            .unwrap();
        assert!(!mounts.has_pending_changes());
        assert!(!mounts.is_pending(&mounts.items()[0]));
        let i = mounts.add(&disks[0].children[0], "/srv/new").unwrap();
        assert!(mounts.is_pending(&mounts.items()[i]));
        assert!(!mounts.is_pending(&mounts.items()[0]));
        mounts.set_mount_point(0, "/media/other").unwrap();
        assert!(mounts.is_pending(&mounts.items()[0]));
    }

    #[test]
    fn system_and_uuidless_partitions_are_refused() {
        let disks = parse_lsblk(JSON).unwrap();
        let mut mounts = Mounts::default();
        mounts.load(None).unwrap();
        assert!(mounts.add(&disks[0].children[1], "/media/x").is_err());
        assert!(mounts.add(&disks[0].children[2], "/media/x").is_err());
        assert!(mounts.items().is_empty());
        assert!(mounts
            .load(Some(&serde_json::json!({ "unknown": 1 })))
            .is_err());
    }
}
