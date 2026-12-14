//! Montages configurés : entité, règles sur les points de montage, options
//! par système de fichiers (reprises de nix-disk 2.3.5, §6.2).

use serde::{Deserialize, Serialize};

use super::block::Block;

/// Points de montage du système, jamais proposés ni modifiables (parité
/// nix-disk : `/`, `/boot`, `/boot/efi`, `/nix`, `/nix/store`).
pub const CRITICAL_MOUNT_POINTS: &[&str] = &["/", "/boot", "/boot/efi", "/nix", "/nix/store"];

/// Vrai pour un point de montage du système : liste ci-dessus et tout ce qui
/// est sous `/boot/` ou `/nix/`.
pub fn is_critical_mount(mount_point: &str) -> bool {
    CRITICAL_MOUNT_POINTS.contains(&mount_point)
        || mount_point.starts_with("/boot/")
        || mount_point.starts_with("/nix/")
}

/// Chemin stable d'un système de fichiers par son UUID.
pub fn by_uuid_path(uuid: &str) -> String {
    format!("/dev/disk/by-uuid/{uuid}")
}

/// Options de montage d'un système de fichiers neuf : `defaults nofail
/// x-gvfs-show`, plus la compression pour btrfs et les droits pour NTFS.
/// Sans type connu, le type écrit est `auto` (voir [`MountEntry::new`]).
pub fn default_options(fs_type: &str, mount_point: &str) -> Vec<String> {
    let mut options = vec!["defaults", "nofail", "x-gvfs-show"];
    match fs_type {
        "btrfs" => options.push("compress=zstd"),
        "ntfs" | "ntfs3" => options.extend(["uid=1000", "gid=100", "umask=022"]),
        _ => {}
    }
    if mount_point == "/" || mount_point == "/boot" {
        options.retain(|o| *o != "x-gvfs-show");
    }
    options.into_iter().map(str::to_owned).collect()
}

/// Un montage déclaré dans `disks.nix` (`fileSystems."<point>"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountEntry {
    /// Périphérique, normalement `/dev/disk/by-uuid/<uuid>`.
    pub device: String,
    /// Point de montage.
    pub mount_point: String,
    /// `fsType`.
    pub fs_type: String,
    /// `options`.
    pub options: Vec<String>,
}

impl MountEntry {
    /// Montage d'un volume, avec les options par défaut de son système de
    /// fichiers. `None` si le volume n'a pas d'UUID : il n'a pas de nom
    /// stable, nix-disk l'ignorait aussi.
    pub fn new(volume: &Block, mount_point: &str) -> Option<MountEntry> {
        let uuid = volume.uuid.as_deref()?;
        let fs_type = volume.fs_type.as_deref().unwrap_or("auto");
        Some(MountEntry {
            device: by_uuid_path(uuid),
            mount_point: mount_point.to_owned(),
            fs_type: fs_type.to_owned(),
            options: default_options(fs_type, mount_point),
        })
    }
}

/// Désignation d'un périphérique dans un `device = "…"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceRef {
    /// `/dev/disk/by-uuid/…`.
    Uuid(String),
    /// `/dev/disk/by-label/…`.
    Label(String),
    /// `/dev/disk/by-partuuid/…`.
    PartUuid(String),
    /// `/dev/disk/by-partlabel/…`.
    PartLabel(String),
    /// Autre chemin (`/dev/sda1`, `/dev/mapper/…`).
    Path(String),
    /// Pas un chemin de périphérique (`tmpfs`, `//nas/share`…) ou lien
    /// `by-id`/`by-path` qu'on ne sait pas résoudre sans le système.
    Unknown,
}

impl DeviceRef {
    /// Analyse un `device`.
    pub fn parse(device: &str) -> DeviceRef {
        let by = |dir: &str| device.strip_prefix(dir).map(str::to_owned);
        if let Some(v) = by("/dev/disk/by-uuid/") {
            DeviceRef::Uuid(v)
        } else if let Some(v) = by("/dev/disk/by-label/") {
            DeviceRef::Label(v)
        } else if let Some(v) = by("/dev/disk/by-partuuid/") {
            DeviceRef::PartUuid(v)
        } else if let Some(v) = by("/dev/disk/by-partlabel/") {
            DeviceRef::PartLabel(v)
        } else if device.starts_with("/dev/disk/") || !device.starts_with("/dev/") {
            DeviceRef::Unknown
        } else {
            DeviceRef::Path(device.to_owned())
        }
    }

    /// `Some(vrai)` si `block` est ce périphérique, `None` si la désignation
    /// ne se compare pas à `lsblk`.
    pub fn matches(&self, block: &Block) -> Option<bool> {
        let eq =
            |a: &Option<String>, b: &str| a.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(b));
        match self {
            DeviceRef::Uuid(v) => Some(eq(&block.uuid, v)),
            DeviceRef::Label(v) => Some(block.label.as_deref() == Some(v.as_str())),
            DeviceRef::PartUuid(v) => Some(eq(&block.part_uuid, v)),
            DeviceRef::PartLabel(v) => Some(block.part_label.as_deref() == Some(v.as_str())),
            DeviceRef::Path(v) => Some(&block.path == v),
            DeviceRef::Unknown => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_match_nix_disk() {
        let o = |fs, mp| default_options(fs, mp).join(" ");
        assert_eq!(o("ext4", "/media/a"), "defaults nofail x-gvfs-show");
        assert_eq!(
            o("btrfs", "/media/a"),
            "defaults nofail x-gvfs-show compress=zstd"
        );
        assert!(o("ntfs3", "/media/a").ends_with("uid=1000 gid=100 umask=022"));
        assert_eq!(o("ext4", "/"), "defaults nofail");
    }

    #[test]
    fn critical_mounts() {
        for m in ["/", "/boot", "/boot/efi", "/nix", "/nix/store", "/nix/var"] {
            assert!(is_critical_mount(m), "{m}");
        }
        for m in ["/home", "/media/data", "/bootstrap", "/nixos"] {
            assert!(!is_critical_mount(m), "{m}");
        }
    }

    #[test]
    fn device_refs() {
        assert_eq!(
            DeviceRef::parse("/dev/disk/by-uuid/AB"),
            DeviceRef::Uuid("AB".into())
        );
        assert_eq!(
            DeviceRef::parse("/dev/sda1"),
            DeviceRef::Path("/dev/sda1".into())
        );
        assert_eq!(DeviceRef::parse("/dev/disk/by-id/x"), DeviceRef::Unknown);
        assert_eq!(DeviceRef::parse("tmpfs"), DeviceRef::Unknown);
    }
}
