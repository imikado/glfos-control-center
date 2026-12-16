//! Domaine de `format` : ce qu'on a le droit de formater, le contrôle du
//! disque, l'étiquette, le port du formatage. **Sans E/S** (§4.1, §4.8).
//!
//! Le même contrôle ([`check_disk`]) sert à l'interface (griser le bouton,
//! afficher la raison) et au handler root, qui le refait sur une lecture
//! **neuve** de `lsblk` au moment d'agir.

use glfos_panel_api::ValidationError;

use crate::shared::Disk;

/// Taille maximale de l'étiquette ext4, en octets.
pub const MAX_LABEL_BYTES: usize = 16;

/// Ce qui identifie un disque entre l'affichage et l'action : si l'un de ces
/// éléments a changé, le disque n'est plus celui que l'utilisateur a vu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskIdentity {
    /// Taille en octets.
    pub size: u64,
    /// Modèle.
    pub model: Option<String>,
    /// Numéro de série.
    pub serial: Option<String>,
}

impl DiskIdentity {
    /// Identité d'un disque lu.
    pub fn of(disk: &Disk) -> Self {
        DiskIdentity {
            size: disk.size,
            model: disk.model.clone(),
            serial: disk.serial.clone(),
        }
    }
}

/// Compte proposé comme propriétaire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    /// Nom de connexion.
    pub name: String,
    /// UID.
    pub uid: u32,
    /// GID du groupe principal.
    pub gid: u32,
}

/// Demande de formatage (GPT, une partition ext4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatRequest {
    /// Disque entier, `/dev/sdb`.
    pub device: String,
    /// Étiquette du système de fichiers (peut être vide).
    pub label: String,
    /// Propriétaire de la racine du système de fichiers.
    pub owner_uid: u32,
    /// Groupe propriétaire.
    pub owner_gid: u32,
    /// Disque tel qu'affiché à l'utilisateur.
    pub identity: DiskIdentity,
}

/// Pourquoi un disque ne peut pas être formaté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Pas un disque entier (partition, volume déchiffré…).
    NotADisk,
    /// Disque en lecture seule.
    ReadOnly,
    /// Une partition est montée ou sert de swap.
    InUse,
    /// Le système (`/`, `/boot`, `/nix`) est ici.
    HoldsSystem,
    /// Membre d'un pool ou d'une grappe (ZFS, RAID, LVM, btrfs/bcachefs
    /// multi-périphériques monté depuis un autre membre).
    PoolMember,
}

impl Refusal {
    /// Raison lisible (msgid gettext).
    pub fn message(&self) -> &'static str {
        match self {
            Refusal::NotADisk => "This is not a whole disk",
            Refusal::ReadOnly => "This disk is read-only",
            Refusal::InUse => "This disk has mounted partitions or is used as swap",
            Refusal::HoldsSystem => "This disk holds the operating system",
            Refusal::PoolMember => "This disk is a member of a storage pool or array",
        }
    }
}

/// Systèmes de fichiers de membres de pool : jamais formatables, même si
/// `lsblk` ne montre aucun montage sur ce bloc (pool importé, grappe active).
const POOL_MEMBER_FS: &[&str] = &["zfs_member", "linux_raid_member", "LVM2_member"];

fn holds_pool_member(block: &Disk) -> bool {
    block
        .fs_type
        .as_deref()
        .is_some_and(|fs| POOL_MEMBER_FS.contains(&fs))
        || block.children.iter().any(holds_pool_member)
}

/// UUID de système de fichiers de ce bloc et de ses descendants.
fn collect_uuids<'a>(block: &'a Disk, out: &mut Vec<&'a str>) {
    out.extend(block.uuid.as_deref());
    for child in &block.children {
        collect_uuids(child, out);
    }
}

/// UUID des blocs montés de ce bloc et de ses descendants.
fn collect_mounted_uuids<'a>(block: &'a Disk, out: &mut Vec<&'a str>) {
    if !block.mountpoints.is_empty() {
        out.extend(block.uuid.as_deref());
    }
    for child in &block.children {
        collect_mounted_uuids(child, out);
    }
}

/// Vrai si un bloc monté d'un **autre** disque porte l'UUID d'un système de
/// fichiers de ce disque (btrfs ou bcachefs sur plusieurs périphériques : le
/// montage n'apparaît que sur un des membres).
fn shares_mounted_filesystem(disk: &Disk, all: &[Disk]) -> bool {
    let mut mine = Vec::new();
    collect_uuids(disk, &mut mine);
    if mine.is_empty() {
        return false;
    }
    let mut mounted = Vec::new();
    for other in all.iter().filter(|d| d.path != disk.path) {
        collect_mounted_uuids(other, &mut mounted);
    }
    mine.iter().any(|u| mounted.contains(u))
}

/// Contrôle un disque lu seul (sans connaître les autres disques) : voir
/// [`check_disk_among`], à préférer dès qu'on a la liste complète.
pub fn check_disk(disk: &Disk) -> Result<(), Refusal> {
    check_disk_among(disk, &[])
}

/// Contrôle un disque lu : entier, écrivable, ni monté ni système, ni membre
/// d'un pool ; `all` est la lecture complète de `lsblk` (BUG-INTEG-00-006).
pub fn check_disk_among(disk: &Disk, all: &[Disk]) -> Result<(), Refusal> {
    if !disk.is_disk() {
        return Err(Refusal::NotADisk);
    }
    if disk.holds_critical_mount() {
        return Err(Refusal::HoldsSystem);
    }
    if disk.is_in_use() {
        return Err(Refusal::InUse);
    }
    if holds_pool_member(disk) || shares_mounted_filesystem(disk, all) {
        return Err(Refusal::PoolMember);
    }
    if disk.read_only {
        return Err(Refusal::ReadOnly);
    }
    Ok(())
}

/// Nom de périphérique accepté (`sda`, `vdb`, `nvme0n1`, `mmcblk0`…) : une
/// liste fermée de formes de disques entiers, jamais un chemin libre.
fn is_whole_disk_name(name: &str) -> bool {
    let letters =
        |rest: &str| (1..=3).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_lowercase());
    let digits = |s: &str| !s.is_empty() && s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit());
    for prefix in ["sd", "vd", "xvd", "hd"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            return letters(rest);
        }
    }
    if let Some(rest) = name.strip_prefix("nvme") {
        return rest
            .split_once('n')
            .is_some_and(|(controller, namespace)| digits(controller) && digits(namespace));
    }
    if let Some(rest) = name.strip_prefix("mmcblk") {
        return digits(rest);
    }
    false
}

/// `/dev/<nom de disque entier>` : seul chemin que le formatage accepte.
pub fn is_formattable_path(path: &str) -> bool {
    path.strip_prefix("/dev/").is_some_and(is_whole_disk_name)
}

/// Chemin de la première partition créée sur `device` : `p1` après un nom qui
/// finit par un chiffre (`nvme0n1p1`, `mmcblk0p1`), `1` sinon (`sdb1`).
pub fn first_partition_path(device: &str) -> String {
    if device.ends_with(|c: char| c.is_ascii_digit()) {
        format!("{device}p1")
    } else {
        format!("{device}1")
    }
}

/// Étiquette ext4 : au plus 16 octets, ni caractère de contrôle ni `/`.
/// Une étiquette vide est permise (aucun `-L`).
pub fn validate_label(label: &str) -> Result<(), ValidationError> {
    let bad = |message: &str| Err(ValidationError::new(message).at("format", "label"));
    if label.len() > MAX_LABEL_BYTES {
        return bad("The label is too long (16 bytes at most)");
    }
    if label.chars().any(|c| c.is_control() || c == '/') {
        return bad("The label contains a forbidden character");
    }
    Ok(())
}

/// Contrôle complet d'une demande, côté interface comme côté root.
pub fn validate_request(request: &FormatRequest) -> Result<(), ValidationError> {
    if !is_formattable_path(&request.device) {
        return Err(
            ValidationError::new("This is not a disk that can be formatted").at("format", "device"),
        );
    }
    validate_label(&request.label)?;
    if request.owner_uid >= 60000 || request.owner_gid >= 60000 {
        return Err(ValidationError::new("The owner is not a regular user").at("format", "owner"));
    }
    Ok(())
}

/// Contrôle d'une demande contre une lecture **neuve** de `lsblk` : le disque
/// existe, est toujours celui qui a été affiché, et peut être formaté.
pub fn revalidate(request: &FormatRequest, disks: &[Disk]) -> Result<(), String> {
    validate_request(request).map_err(|e| e.message)?;
    let disk = disks
        .iter()
        .find(|d| d.path == request.device)
        .ok_or_else(|| format!("{} was not found", request.device))?;
    if DiskIdentity::of(disk) != request.identity {
        return Err(format!(
            "{} has changed since it was displayed (size, model or serial number)",
            request.device
        ));
    }
    check_disk_among(disk, disks).map_err(|r| format!("{}: {}", request.device, r.message()))
}

/// Échec du formatage vu de l'interface.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormatError {
    /// Authentification annulée : rien n'a été fait, aucun message d'erreur.
    #[error("cancelled")]
    Cancelled,
    /// Le helper ou un programme a échoué.
    #[error("{0}")]
    Failed(String),
}

/// Port du formatage (action immédiate du helper, §5.6). Bloquant : à
/// appeler hors du thread GTK.
pub trait DiskFormatter: Send + Sync {
    /// Formate le disque ; `Ok` seulement si tout a réussi.
    fn format(&self, request: &FormatRequest) -> Result<(), FormatError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::parse_lsblk;

    #[test]
    fn only_whole_disk_names_are_accepted() {
        for ok in [
            "/dev/sda",
            "/dev/sdab",
            "/dev/vdb",
            "/dev/nvme0n1",
            "/dev/mmcblk0",
            "/dev/xvda",
            "/dev/hdc",
        ] {
            assert!(is_formattable_path(ok), "{ok}");
        }
        for bad in [
            "",
            "sda",
            "/dev/sda1",
            "/dev/nvme0n1p1",
            "/dev/mmcblk0p1",
            "/dev/",
            "/dev/sd",
            "/dev/../etc/passwd",
            "/dev/sda ",
            "/dev/sda\n",
            "/dev/mapper/x",
            "/dev/disk/by-id/x",
            "/dev/null",
            "/dev/zero",
            "/dev/loop0",
            "/dev/sr0",
            "/dev/dm-0",
            "/etc/passwd",
            "/dev/sda/../sdb",
            "/dev/SDA",
            "/dev/sdabcd",
            "/dev/nvme0n",
            "/dev/nvmen1",
            "/dev/nvme0",
            "//dev/sda",
            "/dev//sda",
        ] {
            assert!(!is_formattable_path(bad), "{bad:?}");
        }
    }

    #[test]
    fn partition_names() {
        assert_eq!(first_partition_path("/dev/sdb"), "/dev/sdb1");
        assert_eq!(first_partition_path("/dev/nvme0n1"), "/dev/nvme0n1p1");
        assert_eq!(first_partition_path("/dev/mmcblk0"), "/dev/mmcblk0p1");
    }

    #[test]
    fn labels() {
        assert!(validate_label("").is_ok());
        assert!(validate_label("Données é").is_ok());
        assert!(validate_label("0123456789abcdef").is_ok());
        assert!(validate_label("0123456789abcdefg").is_err());
        assert!(validate_label("a/b").is_err());
        assert!(validate_label("a\nb").is_err());
        // 8 caractères mais 17 octets.
        assert!(validate_label("éééééééé!").is_err());
    }

    const JSON: &str = r#"{"blockdevices":[
      {"name":"sda","path":"/dev/sda","type":"disk","size":10,"model":"M","serial":"S","mountpoints":[null],
       "children":[{"name":"sda1","path":"/dev/sda1","type":"part","size":10,"fstype":"ext4","mountpoints":["/"]}]},
      {"name":"sdb","path":"/dev/sdb","type":"disk","size":20,"model":"M2","serial":"S2","mountpoints":[null],
       "children":[{"name":"sdb1","path":"/dev/sdb1","type":"part","size":20,"fstype":"ext4","mountpoints":["/media/x"]}]},
      {"name":"sdc","path":"/dev/sdc","type":"disk","size":30,"model":"M3","serial":"S3","mountpoints":[null],
       "children":[{"name":"sdc1","path":"/dev/sdc1","type":"part","size":30,"fstype":"swap","mountpoints":["[SWAP]"]}]},
      {"name":"sdd","path":"/dev/sdd","type":"disk","size":40,"model":"M4","serial":"S4","ro":true,"mountpoints":[null]},
      {"name":"sde","path":"/dev/sde","type":"disk","size":50,"model":"M5","serial":"S5","mountpoints":[null],
       "children":[{"name":"sde1","path":"/dev/sde1","type":"part","size":50,"fstype":"ext4","mountpoints":[null]}]}
    ]}"#;

    fn request(disks: &[Disk], device: &str) -> FormatRequest {
        let identity = disks
            .iter()
            .find(|d| d.path == device)
            .map(DiskIdentity::of)
            .unwrap_or(DiskIdentity {
                size: 0,
                model: None,
                serial: None,
            });
        FormatRequest {
            device: device.into(),
            label: "Data".into(),
            owner_uid: 1000,
            owner_gid: 100,
            identity,
        }
    }

    #[test]
    fn mounted_system_swap_and_readonly_disks_are_refused() {
        let disks = parse_lsblk(JSON).unwrap();
        let by_path = |p: &str| disks.iter().find(|d| d.path == p).unwrap();
        assert_eq!(check_disk(by_path("/dev/sda")), Err(Refusal::HoldsSystem));
        assert_eq!(check_disk(by_path("/dev/sdb")), Err(Refusal::InUse));
        assert_eq!(check_disk(by_path("/dev/sdc")), Err(Refusal::InUse));
        assert_eq!(check_disk(by_path("/dev/sdd")), Err(Refusal::ReadOnly));
        assert_eq!(check_disk(by_path("/dev/sde")), Ok(()));
        assert_eq!(
            check_disk(&by_path("/dev/sde").children[0]),
            Err(Refusal::NotADisk)
        );
        for device in ["/dev/sda", "/dev/sdb", "/dev/sdc", "/dev/sdd"] {
            assert!(
                revalidate(&request(&disks, device), &disks).is_err(),
                "{device}"
            );
        }
        assert_eq!(revalidate(&request(&disks, "/dev/sde"), &disks), Ok(()));
    }

    /// BUG-INTEG-00-006 : un disque membre d'un pool dont le montage n'est
    /// visible que sur un autre membre est refusé (UI et handler root).
    #[test]
    fn pool_members_are_refused() {
        let json = r#"{"blockdevices":[
          {"name":"sda","path":"/dev/sda","type":"disk","size":100,"children":[
            {"name":"sda1","type":"part","size":100,"fstype":"btrfs","uuid":"pool","mountpoints":["/data"]}]},
          {"name":"sdb","path":"/dev/sdb","type":"disk","size":100,"children":[
            {"name":"sdb1","type":"part","size":100,"fstype":"btrfs","uuid":"pool"}]},
          {"name":"sdc","path":"/dev/sdc","type":"disk","size":100,"children":[
            {"name":"sdc1","type":"part","size":100,"fstype":"zfs_member","uuid":"z"}]},
          {"name":"sdd","path":"/dev/sdd","type":"disk","size":100,"children":[
            {"name":"sdd1","type":"part","size":100,"fstype":"linux_raid_member","uuid":"r"}]},
          {"name":"sde","path":"/dev/sde","type":"disk","size":100,"children":[
            {"name":"sde1","type":"part","size":100,"fstype":"btrfs","uuid":"alone"}]}
        ]}"#;
        let disks = parse_lsblk(json).unwrap();
        let by = |p: &str| disks.iter().find(|d| d.path == p).unwrap();
        for device in ["/dev/sdb", "/dev/sdc", "/dev/sdd"] {
            assert_eq!(
                check_disk_among(by(device), &disks),
                Err(Refusal::PoolMember),
                "{device}"
            );
            assert!(revalidate(&request(&disks, device), &disks).is_err());
        }
        assert_eq!(check_disk_among(by("/dev/sde"), &disks), Ok(()));
    }

    #[test]
    fn a_changed_or_vanished_disk_is_refused() {
        let disks = parse_lsblk(JSON).unwrap();
        let mut req = request(&disks, "/dev/sde");
        req.identity.size += 1;
        assert!(revalidate(&req, &disks).unwrap_err().contains("changed"));
        let mut req = request(&disks, "/dev/sde");
        req.identity.serial = Some("OTHER".into());
        assert!(revalidate(&req, &disks).is_err());
        let req = request(&disks, "/dev/sdz");
        assert!(revalidate(&req, &disks).unwrap_err().contains("not found"));
        // La partition d'un disque n'est jamais acceptée.
        let req = request(&disks, "/dev/sde1");
        assert!(revalidate(&req, &disks).is_err());
    }
}
