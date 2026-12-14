//! Domaine de `missing` : détection des montages configurés dont le
//! périphérique n'existe plus, **sans E/S** (§4.8).

use crate::shared::{Block, DeviceRef, Disk, MountEntry};

/// Montage dont le périphérique est introuvable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingMount {
    /// Point de montage configuré.
    pub mount_point: String,
    /// Périphérique introuvable.
    pub device: String,
}

fn every_block<'a>(disks: &'a [Disk], out: &mut Vec<&'a Block>) {
    fn walk<'a>(block: &'a Block, out: &mut Vec<&'a Block>) {
        out.push(block);
        for child in &block.children {
            walk(child, out);
        }
    }
    for disk in disks {
        walk(disk, out);
    }
}

/// Montages dont le périphérique n'est dans aucun disque. Un `device` qu'on
/// ne peut pas comparer à `lsblk` (`by-id`, `tmpfs`…) n'est jamais déclaré
/// absent : mieux vaut ne rien proposer que supprimer à tort.
pub fn detect(configured: &[MountEntry], disks: &[Disk]) -> Vec<MissingMount> {
    let mut blocks = Vec::new();
    every_block(disks, &mut blocks);
    configured
        .iter()
        .filter(|entry| {
            let device = DeviceRef::parse(&entry.device);
            if device == DeviceRef::Unknown {
                return false;
            }
            !blocks.iter().any(|b| device.matches(b) == Some(true))
        })
        .map(|entry| MissingMount {
            mount_point: entry.mount_point.clone(),
            device: entry.device.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::parse_lsblk;

    fn entry(device: &str, mp: &str) -> MountEntry {
        MountEntry {
            device: device.into(),
            mount_point: mp.into(),
            fs_type: "ext4".into(),
            options: vec![],
        }
    }

    #[test]
    fn detects_only_what_is_really_absent() {
        let disks = parse_lsblk(
            r#"{"blockdevices":[{"name":"sda","path":"/dev/sda","type":"disk","size":1,"children":[
              {"name":"sda1","path":"/dev/sda1","type":"part","size":1,"fstype":"ext4","uuid":"AA-1","label":"Data"}]}]}"#,
        )
        .unwrap();
        let configured = vec![
            entry("/dev/disk/by-uuid/aa-1", "/media/a"),
            entry("/dev/disk/by-uuid/gone", "/media/b"),
            entry("/dev/disk/by-label/Data", "/media/c"),
            entry("/dev/disk/by-label/Old", "/media/d"),
            entry("/dev/disk/by-id/ata-x", "/media/e"),
            entry("/dev/sda1", "/media/f"),
            entry("/dev/sdz9", "/media/g"),
        ];
        let missing: Vec<_> = detect(&configured, &disks)
            .into_iter()
            .map(|m| m.mount_point)
            .collect();
        assert_eq!(missing, ["/media/b", "/media/d", "/media/g"]);
    }
}
