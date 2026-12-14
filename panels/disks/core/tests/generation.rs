//! Génération de `disks.nix` : snapshots, validité, propriétés.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;
use common::*;
use glfos_panel_disks::nix::reader::read_mounts;
use glfos_panel_disks::nix::{decode_settings, render};
use glfos_panel_disks::shared::{default_options, MountEntry};
use glfos_panel_testkit::insta;
use glfos_panel_testkit::proptest::prelude::*;
use glfos_panel_testkit::snapshot;

fn entry(dev: &str, mp: &str, fs: &str) -> MountEntry {
    MountEntry {
        device: dev.into(),
        mount_point: mp.into(),
        fs_type: fs.into(),
        options: default_options(fs, mp),
    }
}

fn representative() -> Vec<MountEntry> {
    vec![
        entry(
            "/dev/disk/by-uuid/00000000-0000-4000-8000-000000000f01",
            "/media/ext4",
            "ext4",
        ),
        entry(
            "/dev/disk/by-uuid/00000000-0000-4000-8000-000000000f02",
            "/media/btrfs",
            "btrfs",
        ),
        entry("/dev/disk/by-uuid/0000000000000F03", "/media/ntfs", "ntfs"),
        entry(
            "/dev/disk/by-uuid/0000000000000F04",
            "/media/ntfs3",
            "ntfs3",
        ),
        entry("/dev/disk/by-uuid/FFFF-0F05", "/media/vfat", "vfat"),
        entry("/dev/disk/by-uuid/FFFF-0F06", "/media/exfat", "exfat"),
        entry(
            "/dev/disk/by-uuid/00000000-0000-4000-8000-000000000f07",
            "/media/xfs",
            "xfs",
        ),
        entry(
            "/dev/disk/by-uuid/00000000-0000-4000-8000-000000000f08",
            "/media/inconnu",
            "auto",
        ),
        // Plusieurs points pour une même partition, nom avec espace et guillemet (échappés).
        entry(
            "/dev/disk/by-uuid/00000000-0000-4000-8000-000000000f02",
            "/media/btrfs-bis",
            "btrfs",
        ),
        entry(
            "/dev/disk/by-uuid/00000000-0000-4000-8000-000000000f09",
            "/media/Mon \"Disque\" é",
            "ext4",
        ),
        MountEntry {
            options: vec![],
            ..entry(
                "/dev/disk/by-label/SANS-OPTION",
                "/media/sans-option",
                "ext4",
            )
        },
    ]
}

fn bound<F: FnOnce()>(f: F) {
    snapshot::settings().bind(f);
}

#[test]
fn snapshot_every_filesystem_type() {
    let nix = render(&representative());
    glfos_nix::validate::check_syntax(&nix).unwrap();
    bound(|| insta::assert_snapshot!("disks-all-filesystems", nix));
}

#[test]
fn snapshot_empty_configuration() {
    let nix = render(&[]);
    glfos_nix::validate::check_syntax(&nix).unwrap();
    bound(|| insta::assert_snapshot!("disks-empty", nix));
}

#[test]
fn snapshot_of_a_backend_after_adding_mounts_to_two_partitions() {
    use glfos_panel_api::{FileOp, PanelBackend};
    let mut b = load(
        &glfos_panel_testkit::NixosTree::fresh_install(),
        &fixture("lsblk-format-sandbox.json"),
    );
    b.add_mount("/dev/sde1", "/media/cle").unwrap();
    b.add_mount("/dev/sde1", "/media/cle-bis").unwrap();
    b.add_mount("/dev/nvme0n1p1", "/media/windows").unwrap();
    let c = b.contribution().unwrap();
    let write = |suffix: &str| {
        c.files.iter().find_map(|op| match op {
            FileOp::Write { path, content, .. } if path.as_str().ends_with(suffix) => {
                Some(content.clone())
            }
            _ => None,
        })
    };
    let nix = write("disks.nix").unwrap();
    glfos_nix::validate::check_syntax(&nix).unwrap();
    bound(|| insta::assert_snapshot!("disks-after-add", nix));
    let json = write("settings.json").unwrap();
    bound(|| insta::assert_snapshot!("disks-settings-after-add", json));
    assert!(decode_settings(json.as_bytes()).is_ok());
    // ntfs : droits imposés ; l'ordre est trié par point de montage.
    assert!(nix.contains("umask=022"));
    let (m, _) = mounts_of(&nix);
    let keys: Vec<_> = m.keys().cloned().collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted);
}

#[test]
fn rendering_is_deterministic_whatever_the_input_order() {
    let a = representative();
    let mut b = a.clone();
    b.reverse();
    assert_eq!(render(&a), render(&b));
}

proptest! {
    /// Entrées arbitraires (noms hostiles compris) : jamais de Nix invalide, relecture identique.
    #[test]
    fn any_mount_renders_valid_nix_and_round_trips(
        mp in "/[ -~é\\n\\t\"\\\\$]{0,20}",
        dev in "/dev/disk/by-uuid/[ -~é\"\\\\$]{1,20}",
        fs in "[a-z0-9]{1,8}",
        opts in glfos_panel_testkit::proptest::collection::vec("[ -~é\"\\\\$]{1,10}", 0..4),
    ) {
        let m = MountEntry { device: dev, mount_point: mp.clone(), fs_type: fs, options: opts };
        let nix = render(std::slice::from_ref(&m));
        prop_assert!(glfos_nix::validate::check_syntax(&nix).is_ok(), "{nix}");
        prop_assert_eq!(read_mounts(&nix).unwrap(), vec![m]);
    }

    /// Un point de montage accepté par la validation est toujours écrit en Nix valide.
    #[test]
    fn accepted_mount_points_are_safe(mp in "[ -~é\\n\\t]{0,30}") {
        if glfos_panel_disks::mounts::domain::validate_mount_point(&mp).is_ok() {
            prop_assert!(mp.starts_with('/') && !mp.contains(".."));
            prop_assert!(!mp.chars().any(|c| c.is_control() || c == ' '));
            let nix = render(&[entry("/dev/disk/by-uuid/1", &mp, "ext4")]);
            prop_assert!(glfos_nix::validate::check_syntax(&nix).is_ok());
        }
    }

    /// Noms de périphériques proposés au formatage : seule la liste fermée passe.
    #[test]
    fn only_closed_list_device_names_parse(dev in "[ -~\\n]{0,24}") {
        use glfos_panel_disks::format::domain::is_formattable_path;
        if is_formattable_path(&dev) {
            let rest = dev.strip_prefix("/dev/").unwrap();
            prop_assert!(rest.chars().all(|c| c.is_ascii_alphanumeric()), "{dev:?}");
            prop_assert!(["sd", "vd", "xvd", "hd", "nvme", "mmcblk"].iter().any(|p| rest.starts_with(p)));
            prop_assert!(!dev.ends_with(|c: char| c.is_ascii_digit()) || rest.starts_with("nvme") || rest.starts_with("mmcblk"));
        }
    }
}
