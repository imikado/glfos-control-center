//! Domaine de `mounts` : réglages (section `mounts` de `settings.json`),
//! validation d'un point de montage, suggestion du défaut `/media/…`.
//! **Sans E/S** (§4.1, §4.8).

use glfos_panel_api::ValidationError;
use serde::{Deserialize, Serialize};

use crate::shared::{is_critical_mount, Block, MountEntry};

/// Nom de la section dans les messages de validation.
const SECTION: &str = "mounts";

/// Réglages de la fonctionnalité.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountsSettings {
    /// Montages configurés, dans l'ordre d'ajout.
    #[serde(default)]
    pub items: Vec<MountEntry>,
}

/// Racines qu'aucun montage ne doit recouvrir.
const RESERVED: &[&str] = &["/dev", "/proc", "/sys", "/run"];

/// Contrôle un point de montage : chemin absolu normalisé, sans espace ni
/// caractère de contrôle, qui ne touche pas au système.
pub fn validate_mount_point(mount_point: &str) -> Result<(), ValidationError> {
    let bad = |message: &str| Err(ValidationError::new(message).at(SECTION, "mount_point"));
    if !mount_point.starts_with('/') {
        return bad("The mount point must be an absolute path");
    }
    if mount_point
        .chars()
        .any(|c| c.is_control() || c.is_whitespace())
    {
        return bad("The mount point must not contain spaces or control characters");
    }
    if mount_point.contains('"') || mount_point.contains('\\') || mount_point.contains("${") {
        return bad("The mount point contains a forbidden character");
    }
    if mount_point.len() > 1
        && (mount_point.ends_with('/')
            || mount_point.contains("//")
            || mount_point
                .split('/')
                .any(|part| part == "." || part == ".."))
    {
        return bad("The mount point must be a normalized path");
    }
    if is_critical_mount(mount_point)
        || RESERVED
            .iter()
            .any(|r| mount_point == *r || mount_point.starts_with(&format!("{r}/")))
    {
        return bad("This mount point belongs to the system and cannot be used");
    }
    Ok(())
}

/// Contrôle une entrée contre les autres : point valide et unique.
pub fn validate_entry(entry: &MountEntry, others: &[MountEntry]) -> Result<(), ValidationError> {
    validate_mount_point(&entry.mount_point)?;
    if entry.device.is_empty() || entry.fs_type.is_empty() {
        return Err(
            ValidationError::new("The mount has no device or file system").at(SECTION, "device"),
        );
    }
    if others.iter().any(|o| o.mount_point == entry.mount_point) {
        return Err(
            ValidationError::new("This mount point is already used").at(SECTION, "mount_point")
        );
    }
    Ok(())
}

/// Valide l'ensemble des réglages.
pub fn validate(settings: &MountsSettings) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    for (i, entry) in settings.items.iter().enumerate() {
        let others: Vec<MountEntry> = settings
            .items
            .iter()
            .enumerate()
            .filter(|(j, _)| *j < i)
            .map(|(_, e)| e.clone())
            .collect();
        if let Err(e) = validate_entry(entry, &others) {
            errors.push(e);
        }
    }
    errors
}

/// Point de montage proposé par défaut : `/media/<étiquette ou nom>`, sans
/// caractère interdit et jamais déjà pris.
pub fn suggest_mount_point(volume: &Block, taken: &[MountEntry]) -> String {
    let base: String = volume
        .label
        .as_deref()
        .unwrap_or(&volume.name)
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches(|c| c == '-' || c == '.')
        .to_owned();
    let base = if base.is_empty() {
        "disk".to_owned()
    } else {
        base
    };
    let mut candidate = format!("/media/{base}");
    let mut n = 2;
    while taken.iter().any(|t| t.mount_point == candidate) {
        candidate = format!("/media/{base}-{n}");
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(mp: &str) -> MountEntry {
        MountEntry {
            device: "/dev/disk/by-uuid/x".into(),
            mount_point: mp.into(),
            fs_type: "ext4".into(),
            options: vec![],
        }
    }

    #[test]
    fn mount_point_rules() {
        for ok in ["/media/data", "/srv/backup", "/home/é"] {
            assert!(validate_mount_point(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "media",
            "/",
            "/boot",
            "/boot/efi",
            "/nix/store",
            "/media/a b",
            "/media/a\n",
            "/media/../etc",
            "/media/",
            "//media",
            "/media/\"x",
            "/run/media",
            "/dev",
            "/media/${x}",
        ] {
            assert!(validate_mount_point(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn duplicates_are_refused() {
        assert!(validate_entry(&entry("/media/a"), &[entry("/media/a")]).is_err());
        let settings = MountsSettings {
            items: vec![entry("/media/a"), entry("/media/a")],
        };
        assert_eq!(validate(&settings).len(), 1);
    }

    #[test]
    fn suggestion_avoids_taken_points() {
        let json = r#"{"blockdevices":[{"name":"sdb","type":"disk","size":1,"children":[
          {"name":"sdb1","type":"part","size":1,"fstype":"ext4","uuid":"u","label":"Mes Jeux é"}]}]}"#;
        let disks = crate::shared::parse_lsblk(json).unwrap();
        let vol = &disks[0].children[0];
        assert_eq!(suggest_mount_point(vol, &[]), "/media/Mes-Jeux-é");
        assert_eq!(
            suggest_mount_point(vol, &[entry("/media/Mes-Jeux-é")]),
            "/media/Mes-Jeux-é-2"
        );
    }
}
