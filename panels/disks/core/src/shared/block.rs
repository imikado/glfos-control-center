//! Périphériques de bloc, tels que `lsblk --json` les décrit (spec §6.2).
//! Pur : aucune E/S, la sortie de `lsblk` est donnée en texte.

use serde::Deserialize;
use serde_json::Value;

use super::mount::is_critical_mount;

/// Colonnes demandées à `lsblk` (celles des fixtures du corpus).
pub const LSBLK_COLUMNS: &str = "NAME,PATH,TYPE,SIZE,FSTYPE,FSVER,LABEL,UUID,PARTUUID,PARTLABEL,MOUNTPOINTS,MODEL,SERIAL,RM,RO,PKNAME,TRAN";

/// Systèmes de fichiers qui ne se montent pas directement.
const NOT_MOUNTABLE: &[&str] = &[
    "crypto_LUKS",
    "LVM2_member",
    "swap",
    "linux_raid_member",
    "zfs_member",
    "bcache",
    "isw_raid_member",
];

/// Type d'un bloc (colonne `TYPE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    /// Disque entier.
    Disk,
    /// Partition.
    Partition,
    /// Volume déchiffré (LUKS).
    Crypt,
    /// Volume logique LVM.
    Lvm,
    /// Autre type (`loop`, `rom`, `raid1`…).
    Other(String),
}

impl BlockKind {
    fn from_lsblk(kind: &str) -> Self {
        match kind {
            "disk" => BlockKind::Disk,
            "part" => BlockKind::Partition,
            "crypt" => BlockKind::Crypt,
            "lvm" => BlockKind::Lvm,
            other => BlockKind::Other(other.to_owned()),
        }
    }
}

/// Un nœud de l'arbre `lsblk`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Nom court (`sda1`).
    pub name: String,
    /// Chemin du périphérique (`/dev/sda1`).
    pub path: String,
    /// Type.
    pub kind: BlockKind,
    /// Taille en octets.
    pub size: u64,
    /// Système de fichiers (`ext4`, `crypto_LUKS`…).
    pub fs_type: Option<String>,
    /// Étiquette du système de fichiers.
    pub label: Option<String>,
    /// UUID du système de fichiers.
    pub uuid: Option<String>,
    /// PARTUUID.
    pub part_uuid: Option<String>,
    /// Étiquette de partition GPT.
    pub part_label: Option<String>,
    /// Points de montage de ce bloc seul (`[SWAP]` compris).
    pub mountpoints: Vec<String>,
    /// Modèle (disques).
    pub model: Option<String>,
    /// Numéro de série (disques).
    pub serial: Option<String>,
    /// Amovible (`RM`).
    pub removable: bool,
    /// Lecture seule (`RO`).
    pub read_only: bool,
    /// Transport (`nvme`, `sata`, `usb`).
    pub transport: Option<String>,
    /// Blocs enfants.
    pub children: Vec<Block>,
}

/// Disque entier (racine de l'arbre).
pub type Disk = Block;

impl Block {
    /// Tous les points de montage de ce bloc et de ses descendants (un
    /// volume déchiffré monté rend le disque occupé).
    pub fn all_mountpoints(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.mountpoints.iter().map(String::as_str).collect();
        for child in &self.children {
            out.extend(child.all_mountpoints());
        }
        out
    }

    /// Vrai si ce bloc ou un descendant est monté ou sert de swap.
    pub fn is_in_use(&self) -> bool {
        !self.all_mountpoints().is_empty()
    }

    /// Vrai si un montage du système (`/`, `/boot`, `/nix`…) est ici ou dessous.
    pub fn holds_critical_mount(&self) -> bool {
        self.all_mountpoints().into_iter().any(is_critical_mount)
    }

    /// Vrai si le bloc porte un système de fichiers qu'on peut monter.
    pub fn is_mountable(&self) -> bool {
        self.fs_type
            .as_deref()
            .is_some_and(|fs| !NOT_MOUNTABLE.contains(&fs))
    }

    /// Les volumes montables de l'arbre (le bloc lui-même s'il est formaté
    /// sans table de partitions, ses partitions, ses volumes déchiffrés).
    pub fn volumes(&self) -> Vec<&Block> {
        let mut out = Vec::new();
        if self.is_mountable() {
            out.push(self);
        }
        for child in &self.children {
            out.extend(child.volumes());
        }
        out
    }

    /// Vrai si le bloc est un disque entier physique.
    pub fn is_disk(&self) -> bool {
        self.kind == BlockKind::Disk
    }
}

#[derive(Deserialize)]
struct Root {
    blockdevices: Vec<Raw>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Raw {
    name: String,
    path: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    size: Value,
    fstype: Option<String>,
    label: Option<String>,
    uuid: Option<String>,
    partuuid: Option<String>,
    partlabel: Option<String>,
    mountpoints: Vec<Option<String>>,
    mountpoint: Option<String>,
    model: Option<String>,
    serial: Option<String>,
    rm: Value,
    ro: Value,
    tran: Option<String>,
    children: Vec<Raw>,
}

/// `lsblk` écrit tantôt un booléen, tantôt `"0"`/`"1"` selon la version.
fn flag(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::String(s) => s == "1" || s == "true",
        Value::Number(n) => n.as_u64() == Some(1),
        _ => false,
    }
}

fn number(value: &Value) -> u64 {
    match value {
        Value::Number(n) => n.as_u64().unwrap_or(0),
        Value::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// Texte lu de `lsblk` (modèle, série, étiquette, UUID…) : sans caractère de
/// contrôle (NUL compris, BUG-QA-03-004), que le périphérique peut y mettre
/// et qui ne doit ni planter le panneau ni finir dans un fichier Nix.
fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.chars().filter(|c| !c.is_control()).collect::<String>())
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

impl Raw {
    fn into_block(self) -> Block {
        let mut mountpoints: Vec<String> = self.mountpoints.into_iter().flatten().collect();
        if mountpoints.is_empty() {
            mountpoints.extend(self.mountpoint);
        }
        let path = self
            .path
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| format!("/dev/{}", self.name));
        Block {
            path,
            kind: BlockKind::from_lsblk(&self.kind),
            size: number(&self.size),
            fs_type: non_empty(self.fstype),
            label: non_empty(self.label),
            uuid: non_empty(self.uuid),
            part_uuid: non_empty(self.partuuid),
            part_label: non_empty(self.partlabel),
            mountpoints,
            model: non_empty(self.model),
            serial: non_empty(self.serial),
            removable: flag(&self.rm),
            read_only: flag(&self.ro),
            transport: non_empty(self.tran),
            children: self.children.into_iter().map(Raw::into_block).collect(),
            name: self.name,
        }
    }
}

/// Lit la sortie de `lsblk --json` : les disques physiques, dans l'ordre,
/// sans les périphériques `zram` ni les lecteurs optiques. Un JSON qui n'a pas
/// la forme attendue est une **erreur**, jamais une liste vide (§4.3).
pub fn parse_lsblk(text: &str) -> Result<Vec<Disk>, String> {
    let root: Root = serde_json::from_str(text).map_err(|e| format!("lsblk output: {e}"))?;
    Ok(root
        .blockdevices
        .into_iter()
        .map(Raw::into_block)
        .filter(|b| b.is_disk() && !b.name.starts_with("zram"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"blockdevices":[
      {"name":"sda","path":"/dev/sda","type":"disk","size":"500107862016","rm":"0","ro":"0","model":"Disk","mountpoints":[null],
       "children":[{"name":"sda1","type":"part","size":1000,"fstype":"ext4","uuid":"u1","mountpoints":["/","/nix/store"]}]},
      {"name":"zram0","type":"disk","size":1,"mountpoints":["[SWAP]"]},
      {"name":"sr0","type":"rom","size":1,"mountpoints":[null]}
    ]}"#;

    #[test]
    fn parses_tree_and_filters() {
        let disks = parse_lsblk(SAMPLE).unwrap();
        assert_eq!(disks.len(), 1);
        let disk = &disks[0];
        assert_eq!(disk.size, 500_107_862_016);
        assert!(!disk.removable);
        assert_eq!(disk.children[0].path, "/dev/sda1");
        assert!(disk.holds_critical_mount());
        assert!(disk.is_in_use());
        assert_eq!(disk.volumes().len(), 1);
    }

    /// BUG-QA-03-004 : des NUL dans model, serial, label ne plantent pas et
    /// ne survivent pas dans les données du panneau.
    #[test]
    fn nul_bytes_in_text_columns_are_removed() {
        let json = r#"{"blockdevices":[{"name":"sdb","type":"disk","size":1,"model":"Mo\u0000del\u0000","serial":"\u0000S1","children":[
          {"name":"sdb1","type":"part","size":1,"fstype":"ext4","uuid":"u\u00001","label":"\u0000\u0000"}]}]}"#;
        let disks = parse_lsblk(json).unwrap();
        assert_eq!(disks[0].model.as_deref(), Some("Model"));
        assert_eq!(disks[0].serial.as_deref(), Some("S1"));
        let vol = &disks[0].children[0];
        assert_eq!(vol.uuid.as_deref(), Some("u1"));
        assert_eq!(vol.label, None);
        let entry = crate::shared::MountEntry::new(vol, "/media/x").unwrap();
        assert!(!format!("{entry:?}").contains("\\u{0}"));
        assert!(!entry.device.contains('\0'));
    }

    #[test]
    fn malformed_output_is_an_error_not_an_empty_list() {
        assert!(parse_lsblk("").is_err());
        assert!(parse_lsblk("{}").is_err());
        assert!(parse_lsblk("[]").is_err());
    }

    #[test]
    fn luks_container_is_not_a_volume_but_its_content_is() {
        let json = r#"{"blockdevices":[{"name":"n","type":"disk","size":1,"children":[
          {"name":"p","type":"part","size":1,"fstype":"crypto_LUKS","children":[
            {"name":"c","type":"crypt","size":1,"fstype":"ext4","uuid":"x","mountpoints":["/home"]}]}]}]}"#;
        let disks = parse_lsblk(json).unwrap();
        let vols = disks[0].volumes();
        assert_eq!(vols.len(), 1);
        assert_eq!(vols[0].name, "c");
        assert!(disks[0].is_in_use());
        assert!(!disks[0].holds_critical_mount());
    }
}
