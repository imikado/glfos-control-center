//! Lecture de `lsblk --json` sur les captures réelles et construites.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;
use common::*;
use glfos_panel_disks::shared::{parse_lsblk, BlockKind};

#[test]
fn real_laptop_capture() {
    let disks = parse_lsblk(&corpus_text("lsblk/glfos-laptop-real-anon.json")).unwrap();
    assert!(!disks.is_empty());
    // Ni zram ni lecteur optique.
    assert!(disks
        .iter()
        .all(|d| !d.name.starts_with("zram") && d.kind == BlockKind::Disk));
    // Le disque système porte / : verrouillé.
    assert!(disks.iter().any(|d| d.holds_critical_mount()));
}

#[test]
fn constructed_capture_luks_ntfs_btrfs_usb() {
    let disks = parse_lsblk(&corpus_text(
        "lsblk/constructed-multi-disk-luks-ntfs-usb.json",
    ))
    .unwrap();
    let vols: Vec<_> = disks.iter().flat_map(|d| d.volumes()).collect();
    // Le conteneur LUKS n'est pas montable, son contenu l'est.
    assert!(vols
        .iter()
        .all(|v| v.fs_type.as_deref() != Some("crypto_LUKS")));
    assert!(disks
        .iter()
        .any(|d| d.children.iter().any(|c| !c.children.is_empty())));
    // btrfs monté deux fois : les deux points sont lus.
    assert!(vols
        .iter()
        .any(|v| v.fs_type.as_deref() == Some("btrfs") && v.mountpoints.len() >= 2));
    // NTFS à étiquette avec espace.
    assert!(vols.iter().any(|v| v.fs_type.as_deref() == Some("ntfs")
        && v.label.as_deref().is_some_and(|l| l.contains(' '))));
    // Clé USB amovible.
    assert!(disks.iter().any(|d| d.removable));
    // Aucun lecteur optique.
    assert!(disks.iter().all(|d| d.kind == BlockKind::Disk));
}

#[test]
fn nvme_btrfs_subvolumes_locks_the_system_disk() {
    let disks = parse_lsblk(&fixture("lsblk-nvme-btrfs-subvolumes.json")).unwrap();
    assert_eq!(disks.len(), 1);
    let d = &disks[0];
    assert!(d.holds_critical_mount() && d.is_in_use());
    assert_eq!(d.volumes().len(), 2);
    let pool = d
        .volumes()
        .into_iter()
        .find(|v| v.fs_type.as_deref() == Some("btrfs"))
        .unwrap();
    assert_eq!(pool.mountpoints, ["/", "/home", "/nix"]);
}

/// Décision d'IMPL-12 : un disque formaté sans table de partitions est proposé
/// (`volumes()` rend le bloc lui-même), contrairement à nix-disk (limite héritée).
#[test]
fn disk_without_partition_table_is_offered() {
    let disks = parse_lsblk(&fixture("lsblk-usb-no-partition-table.json")).unwrap();
    let sdb = disks.iter().find(|d| d.name == "sdb").unwrap();
    assert_eq!(sdb.volumes().len(), 1);
    assert_eq!(sdb.volumes()[0].path, "/dev/sdb");
    // Le disque vide n'a aucun volume montable.
    assert!(disks
        .iter()
        .find(|d| d.name == "sdc")
        .unwrap()
        .volumes()
        .is_empty());
}

#[test]
fn flags_written_as_strings_numbers_or_booleans() {
    let j = r#"{"blockdevices":[
     {"name":"a","type":"disk","size":"10","rm":"1","ro":"0","mountpoints":[null]},
     {"name":"b","type":"disk","size":20,"rm":1,"ro":true,"mountpoints":[null]},
     {"name":"c","type":"disk","size":30,"rm":false,"ro":false,"mountpoint":"/mnt"}]}"#;
    let d = parse_lsblk(j).unwrap();
    assert_eq!(
        (d[0].size, d[0].removable, d[0].read_only),
        (10, true, false)
    );
    assert_eq!(
        (d[1].size, d[1].removable, d[1].read_only),
        (20, true, true)
    );
    assert_eq!(d[2].mountpoints, ["/mnt"]);
    assert_eq!(d[0].path, "/dev/a");
}

#[test]
fn garbage_is_an_error_never_an_empty_list() {
    for bad in [
        "",
        "{",
        "{}",
        "[]",
        "null",
        "{\"blockdevices\": 3}",
        "{\"blockdevices\": [1]}",
    ] {
        assert!(parse_lsblk(bad).is_err(), "{bad:?}");
    }
    assert_eq!(parse_lsblk("{\"blockdevices\": []}").unwrap().len(), 0);
}

#[test]
fn lsblk_failure_degrades_the_panel_instead_of_listing_nothing() {
    use glfos_panel_api::{Availability, PanelBackend};
    use glfos_panel_disks::format::infrastructure::DemoFormatter;
    use glfos_panel_disks::inventory::infrastructure::FailingSource;
    use glfos_panel_testkit::{NixosTree, TestPorts};
    use std::sync::Arc;
    let t = TestPorts::with_tree(&NixosTree::fresh_install());
    let mut b = glfos_panel_disks::DisksBackend::with_parts(
        t.ports(),
        Arc::new(FailingSource("lsblk: boom".into())),
        Arc::new(DemoFormatter::default()),
    );
    let err = b.load_job()().unwrap_err();
    b.on_load_failed(err);
    assert!(matches!(b.availability(), Availability::Degraded(_)));
    assert!(b.features().inventory.disks().is_empty());
    assert!(b.contribution().is_err());
}

#[test]
fn unreadable_lsblk_json_degrades_the_panel() {
    use glfos_panel_api::{Availability, PanelBackend};
    use glfos_panel_testkit::NixosTree;
    let t = glfos_panel_testkit::TestPorts::with_tree(&NixosTree::fresh_install());
    let mut b = glfos_panel_disks::DisksBackend::with_parts(
        t.ports(),
        std::sync::Arc::new(glfos_panel_disks::inventory::infrastructure::StaticSource(
            "{truncated".into(),
        )),
        std::sync::Arc::new(glfos_panel_disks::format::infrastructure::DemoFormatter::default()),
    );
    match b.load_job()() {
        Err(e) => b.on_load_failed(e),
        Ok(d) => b.on_loaded(d).unwrap(),
    }
    assert!(matches!(b.availability(), Availability::Degraded(_)));
}
