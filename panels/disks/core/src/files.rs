//! Lecture des fichiers et de l'inventaire du panneau, exécutée dans la
//! `LoadJob` (hors du thread GTK), à travers les ports (§4.3), et données
//! factices du mode `--demo`.

use std::path::PathBuf;

use glfos_core::contract::{FileSystem, PortError};
use glfos_core::SystemPaths;
use glfos_panel_api::{ExpectedFile, NixosPath, PanelError};

use crate::inventory::domain::BlockSource;
use crate::nix::{self, NIX_FILE, SETTINGS_FILE};
use crate::shared::{parse_lsblk, Disk, MountEntry};
use crate::DESCRIPTOR;

/// `hardware-configuration.nix` : où nix-disk écrivait ses montages
/// (migration « version 0 », §4.6).
pub const LEGACY_FILE: &str = "hardware-configuration.nix";

/// Un fichier tel que lu : contenu (`None` si absent), état attendu, chemin réel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFile {
    /// Chemin relatif à `/etc/nixos`.
    pub path: NixosPath,
    /// Chemin réel (messages d'erreur, §5.8).
    pub real_path: PathBuf,
    /// Contenu.
    pub content: Option<Vec<u8>>,
    /// État attendu, à reporter dans les `FileOp`.
    pub expected: ExpectedFile,
}

/// Tout ce que lit le panneau, en une fois.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// `customConfig/GLF-Apps/disks/settings.json`.
    pub settings: ReadFile,
    /// `customConfig/GLF-Apps/disks/disks.nix`.
    pub nix: ReadFile,
    /// `hardware-configuration.nix` de nix-disk.
    pub hardware: ReadFile,
    /// Disques lus par `lsblk`.
    pub disks: Vec<Disk>,
    /// Comptes pouvant être propriétaires d un disque formaté.
    pub owners: Vec<crate::format::domain::Owner>,
}

fn path(rel: &str) -> Result<NixosPath, PanelError> {
    NixosPath::new(rel).map_err(|e| PanelError::Other(e.to_string()))
}

fn managed(name: &str) -> Result<NixosPath, PanelError> {
    path(&format!("{}/{name}", DESCRIPTOR.glf_apps_dir()))
}

fn read(fs: &dyn FileSystem, paths: &SystemPaths, rel: NixosPath) -> Result<ReadFile, PanelError> {
    let real_path = paths.nixos_file(&rel);
    let (content, expected) = fs.read_expected(&real_path).map_err(|e| match e {
        PortError::Io { path, message } => PanelError::Read { path, message },
        other => PanelError::Read {
            path: real_path.clone(),
            message: other.to_string(),
        },
    })?;
    Ok(ReadFile {
        path: rel,
        real_path,
        content,
        expected,
    })
}

/// Lit `lsblk` : un échec est une erreur de lecture (le panneau passera en
/// `Degraded`), jamais une liste de disques vide.
fn read_disks(source: &dyn BlockSource) -> Result<Vec<Disk>, PanelError> {
    source.read().map_err(|message| PanelError::Read {
        path: PathBuf::from("lsblk"),
        message,
    })
}

/// Comptes humains (UID 1000 à 59999) ; liste vide si la lecture échoue : le
/// formatage n offre alors aucun propriétaire plutôt que d en inventer un.
fn read_owners(users: &dyn glfos_core::contract::SystemUsers) -> Vec<crate::format::domain::Owner> {
    users
        .users()
        .unwrap_or_default()
        .into_iter()
        .filter(|u| u.is_human())
        .map(|u| crate::format::domain::Owner {
            name: u.name,
            uid: u.uid,
            gid: u.gid,
        })
        .collect()
}

/// Lit les fichiers et l inventaire du panneau.
pub fn read_snapshot(
    fs: &dyn FileSystem,
    paths: &SystemPaths,
    source: &dyn BlockSource,
    users: &dyn glfos_core::contract::SystemUsers,
) -> Result<Snapshot, PanelError> {
    Ok(Snapshot {
        settings: read(fs, paths, managed(SETTINGS_FILE)?)?,
        nix: read(fs, paths, managed(NIX_FILE)?)?,
        hardware: read(fs, paths, path(LEGACY_FILE)?)?,
        disks: read_disks(source)?,
        owners: read_owners(users),
    })
}

fn present(paths: &SystemPaths, rel: NixosPath, content: &str) -> ReadFile {
    ReadFile {
        real_path: paths.nixos_file(&rel),
        path: rel,
        expected: ExpectedFile::from_content(Some(content.as_bytes())),
        content: Some(content.as_bytes().to_vec()),
    }
}

fn absent(paths: &SystemPaths, rel: NixosPath) -> ReadFile {
    ReadFile {
        real_path: paths.nixos_file(&rel),
        path: rel,
        content: None,
        expected: ExpectedFile::Absent,
    }
}

/// Sortie `lsblk` factice du mode `--demo` : système sur NVMe, disque de jeux
/// NTFS (étiquette à espace et accents), disque de données ext4 avec deux
/// points de montage, clé USB vide, disque neuf, nom de modèle très long.
pub const DEMO_LSBLK: &str = r#"{"blockdevices":[
 {"name":"nvme0n1","path":"/dev/nvme0n1","type":"disk","size":1000204886016,"model":"Demo NVMe 1TB","serial":"DEMO-0","rm":false,"ro":false,"tran":"nvme","mountpoints":[null],"children":[
  {"name":"nvme0n1p1","path":"/dev/nvme0n1p1","type":"part","size":536870912,"fstype":"vfat","uuid":"AAAA-0001","mountpoints":["/boot"]},
  {"name":"nvme0n1p2","path":"/dev/nvme0n1p2","type":"part","size":999666221056,"fstype":"ext4","uuid":"00000000-0000-4000-8000-000000000001","mountpoints":["/nix/store","/"]}]},
 {"name":"sda","path":"/dev/sda","type":"disk","size":2000398934016,"model":"Demo HDD 2TB","serial":"DEMO-1","rm":false,"ro":false,"tran":"sata","mountpoints":[null],"children":[
  {"name":"sda1","path":"/dev/sda1","type":"part","size":16777216,"partlabel":"Microsoft reserved partition","mountpoints":[null]},
  {"name":"sda2","path":"/dev/sda2","type":"part","size":1000186314752,"fstype":"ntfs","label":"Jeux Windows é","uuid":"0000000000000001","mountpoints":["/media/jeux"]},
  {"name":"sda3","path":"/dev/sda3","type":"part","size":999000000000,"fstype":"btrfs","label":"Archives","uuid":"00000000-0000-4000-8000-000000000002","mountpoints":[null]}]},
 {"name":"sdb","path":"/dev/sdb","type":"disk","size":4000787030016,"model":"Demo Data Disk 4TB","serial":"DEMO-2","rm":false,"ro":false,"tran":"sata","mountpoints":[null],"children":[
  {"name":"sdb1","path":"/dev/sdb1","type":"part","size":4000785104896,"fstype":"ext4","label":"Données","uuid":"00000000-0000-4000-8000-000000000003","mountpoints":["/media/data","/srv/data"]}]},
 {"name":"sdc","path":"/dev/sdc","type":"disk","size":32010928128,"model":"Demo USB stick with a particularly long manufacturer model name","serial":"DEMO-3","rm":true,"ro":false,"tran":"usb","mountpoints":[null]},
 {"name":"sdd","path":"/dev/sdd","type":"disk","size":500107862016,"model":"Demo SSD 500GB","serial":"DEMO-4","rm":false,"ro":false,"tran":"sata","mountpoints":[null],"children":[
  {"name":"sdd1","path":"/dev/sdd1","type":"part","size":500106797056,"fstype":"ext4","uuid":"00000000-0000-4000-8000-000000000004","mountpoints":[null]}]}
]}"#;

/// Montages factices : un disque monté, deux points sur un même disque, un
/// montage dont la partition est absente.
fn demo_mounts() -> Vec<MountEntry> {
    let entry = |uuid: &str, mp: &str, fs: &str| MountEntry {
        device: crate::shared::by_uuid_path(uuid),
        mount_point: mp.into(),
        fs_type: fs.into(),
        options: crate::shared::default_options(fs, mp),
    };
    vec![
        entry("0000000000000001", "/media/jeux", "ntfs"),
        entry(
            "00000000-0000-4000-8000-000000000003",
            "/media/data",
            "ext4",
        ),
        entry("00000000-0000-4000-8000-000000000003", "/srv/data", "ext4"),
        entry(
            "00000000-0000-4000-8000-0000000000ff",
            "/media/ancien-disque",
            "ext4",
        ),
    ]
}

/// Données factices du mode `--demo` (captures, QA) : aucun accès au système.
pub fn demo_snapshot(paths: &SystemPaths) -> Result<Snapshot, PanelError> {
    let mounts = demo_mounts();
    let nix_text = nix::render(&mounts);
    let sections = nix::sections_of(&mounts).map_err(PanelError::Other)?;
    let json = nix::encode_sections(sections, &nix_text);
    Ok(Snapshot {
        settings: present(paths, managed(SETTINGS_FILE)?, &json),
        nix: present(paths, managed(NIX_FILE)?, &nix_text),
        hardware: absent(paths, path(LEGACY_FILE)?),
        disks: parse_lsblk(DEMO_LSBLK).map_err(PanelError::Other)?,
        owners: vec![
            crate::format::domain::Owner {
                name: "glfuser".into(),
                uid: 1000,
                gid: 100,
            },
            crate::format::domain::Owner {
                name: "alice".into(),
                uid: 1001,
                gid: 100,
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_snapshot_is_consistent_with_its_fingerprint() {
        let paths = SystemPaths::under_root("/nonexistent");
        let snapshot = demo_snapshot(&paths).unwrap();
        let file = nix::decode_settings(snapshot.settings.content.as_deref().unwrap()).unwrap();
        assert_eq!(
            file.check(NIX_FILE, snapshot.nix.content.as_deref()),
            glfos_nix::FingerprintCheck::Unchanged
        );
        assert!(snapshot.hardware.content.is_none());
        assert_eq!(snapshot.disks.len(), 5);
    }
}
