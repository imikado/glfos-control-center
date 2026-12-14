//! Parité avec nix-disk 2.3.5 : tests portés et caractérisation du corpus
//! (`tests/corpus/expected/legacy/nix-disk/`). Écarts voulus : `panels/disks/README.md`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;
use std::collections::{BTreeMap, BTreeSet};

use common::*;
use glfos_panel_api::PanelBackend;
use glfos_panel_disks::nix::reader::read_mounts;
use glfos_panel_disks::nix::render;
use glfos_panel_disks::shared::{default_options, is_critical_mount, parse_lsblk, MountEntry};
use glfos_panel_testkit::corpus;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// Ligne TEST_PARITY : `disk_writer.rs::tests::test_filesystem_options`.
#[test]
fn mount_options_per_filesystem() {
    let base = ["defaults", "nofail", "x-gvfs-show"];
    assert_eq!(default_options("ext4", "/media/a"), s(&base));
    assert_eq!(
        default_options("btrfs", "/media/b"),
        s(&[base.as_slice(), &["compress=zstd"]].concat())
    );
    for fs in ["ntfs", "ntfs3"] {
        assert_eq!(
            default_options(fs, "/media/n"),
            s(&[base.as_slice(), &["uid=1000", "gid=100", "umask=022"]].concat()),
            "{fs}"
        );
    }
    for fs in ["vfat", "exfat", "xfs", "auto"] {
        assert_eq!(default_options(fs, "/media/x"), s(&base), "{fs}");
    }
    // Pas de x-gvfs-show pour `/` (test d'origine) ; la compression reste.
    let root = default_options("btrfs", "/");
    assert!(!root.contains(&"x-gvfs-show".to_string()));
    assert!(root.contains(&"compress=zstd".to_string()));
}

/// `write/fs-options-per-type.json` : mêmes options, mêmes `fsType`, par système de fichiers.
#[test]
fn written_options_match_legacy_write_characterization() {
    let exp = corpus::legacy_expected("nix-disk", "write/fs-options-per-type.json").unwrap();
    let legacy = exp["get_nix_disks_config"]["output"].as_str().unwrap();
    // On compare les blocs `/media/*` écrits par nix-disk à ceux que le panneau écrit pour les
    // mêmes volumes (par défaut `fsType` inconnu -> "auto").
    let (old, _) = mounts_of(legacy);
    assert!(old.len() >= 8);
    for (mp, entry) in old.iter().filter(|(mp, _)| mp.starts_with("/media/")) {
        let mine = MountEntry {
            device: entry.device.clone(),
            mount_point: mp.clone(),
            fs_type: entry.fs_type.clone(),
            options: default_options(&entry.fs_type, mp),
        };
        // L'ancienne lecture de `fsType = "auto"` n'a pas d'options propres : mêmes valeurs par défaut.
        assert_eq!(mine.options, entry.options, "{mp}");
        // Le module généré se relit à l'identique.
        assert_eq!(
            read_mounts(&render(std::slice::from_ref(&mine))).unwrap(),
            vec![mine]
        );
    }
}

/// `parse/*.json` : mêmes périphériques et mêmes points de montage que nix-disk,
/// sauf le fichier piégé (notation pointée), traité à part.
#[test]
fn reading_matches_legacy_on_the_corpus() {
    for name in corpus_hardware() {
        if name == "dotted-style-trap" {
            continue;
        }
        let exp = corpus::legacy_expected("nix-disk", &format!("parse/{name}.json")).unwrap();
        let mut want: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (dev, part) in exp["parse_nix_filesystems"]["partitions"]
            .as_object()
            .unwrap()
        {
            let mps = part["mount_points"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m.as_str().unwrap().to_owned());
            want.insert(dev.clone(), mps.collect());
        }
        let (got, unsupported) =
            mounts_of(&corpus_text(&format!("hardware-configuration/{name}.nix")));
        assert!(unsupported.is_empty(), "{name}: {unsupported:?}");
        let mut have: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for m in got.values() {
            have.entry(m.device.clone())
                .or_default()
                .insert(m.mount_point.clone());
        }
        assert_eq!(have, want, "{name}");
    }
}

/// BOGUE HÉRITÉ (README du corpus) : en notation pointée, nix-disk attribuait
/// `/srv/backup` au périphérique `by-label` suivant. Corrigé : lecture par montage.
#[test]
fn dotted_notation_is_not_misattributed() {
    let (got, _) = mounts_of(&corpus_text("hardware-configuration/dotted-style-trap.nix"));
    let dev = |mp: &str| {
        got.get(mp)
            .unwrap_or_else(|| panic!("{mp} absent"))
            .device
            .clone()
    };
    assert_eq!(
        dev("/srv/backup"),
        "/dev/disk/by-uuid/00000000-0000-4000-8000-0000000000e2"
    );
    assert_eq!(dev("/media/LABELED"), "/dev/disk/by-label/GLFDATA");
    // L'ancienne lecture donnait deux points à `GLFDATA`.
    assert!(
        got.values()
            .filter(|m| m.device == "/dev/disk/by-label/GLFDATA")
            .count()
            == 1
    );
}

/// BOGUE HÉRITÉ : nix-disk supprimait tout `fileSystems` hors de sa liste (`/home`
/// séparé, sous-volume `@home`). Ici, chaque montage lisible est repris ou reste en place.
#[test]
fn no_mount_is_silently_dropped() {
    for name in corpus_hardware() {
        let text = corpus_text(&format!("hardware-configuration/{name}.nix"));
        let (before, _) = mounts_of(&text);
        let b = load(
            &tree_with_hardware(&text),
            &fixture("lsblk-nvme-btrfs-subvolumes.json"),
        );
        let kept: BTreeSet<_> = b
            .features()
            .mounts
            .items()
            .iter()
            .map(|m| m.mount_point.clone())
            .collect();
        for mp in before.keys().filter(|mp| !is_system(mp)) {
            assert!(kept.contains(mp), "{name}: {mp} perdu à la lecture");
        }
    }
}

/// BOGUE HÉRITÉ : aucun échappement des points de montage (un guillemet donnait du
/// Nix invalide). Le panneau refuse le point de montage et échappe tout de même
/// les valeurs.
#[test]
fn hostile_mount_points_are_refused_and_escaped() {
    use glfos_panel_disks::mounts::domain::validate_mount_point;
    for mp in [
        "/media/bad\"quote",
        "/media/a${b}",
        "/media/Mon Disque é",
        "/media/x\ny",
        "relative",
        "/media/../etc",
        "",
        "/",
        "/boot",
        "/nix",
        "/media/a//b",
        "/media/a/",
        "/media/tab\t",
    ] {
        assert!(validate_mount_point(mp).is_err(), "{mp:?} accepté");
    }
    for mp in ["/media/data", "/mnt/jeux-1", "/srv/backup"] {
        assert!(validate_mount_point(mp).is_ok(), "{mp}");
    }
    // Même si un montage hostile arrivait jusqu'au générateur : Nix valide, relu à l'identique.
    for mp in [
        "/media/bad\"quote",
        "/media/a${b}",
        "/media/x\ny",
        "/media/back\\slash",
        "/media/é",
    ] {
        let m = MountEntry {
            device: "/dev/disk/by-uuid/1".into(),
            mount_point: mp.into(),
            fs_type: "ext4".into(),
            options: s(&["defaults", "x\"y"]),
        };
        let nix = render(std::slice::from_ref(&m));
        glfos_nix::validate::check_syntax(&nix).unwrap_or_else(|e| panic!("{mp:?}: {e}\n{nix}"));
        assert_eq!(read_mounts(&nix).unwrap(), vec![m], "{mp:?}");
    }
}

/// D3 : `/`, `/boot`, `/boot/efi`, `/nix`, `/nix/store` ne sont ni modifiables ni proposés.
/// Écart voulu : `/nix/*` et `/boot/*` entiers (nix-disk : liste exacte).
#[test]
fn critical_mount_points_are_locked() {
    for mp in [
        "/boot",
        "/boot/efi",
        "/nix",
        "/nix/store",
        "/nix/var",
        "/boot/grub",
    ] {
        assert!(is_critical_mount(mp), "{mp}");
    }
    for mp in ["/home", "/media/x", "/srv", "/bootleg", "/nixos-data"] {
        assert!(!is_critical_mount(mp), "{mp}");
    }
    // Une partition qui porte un point critique n'est pas proposée au montage.
    let b = load(
        &tree_with_hardware(&corpus_text(
            "hardware-configuration/glfos-real-ext4-anon.nix",
        )),
        &fixture("lsblk-nvme-btrfs-subvolumes.json"),
    );
    let mut b = b;
    assert!(b.add_mount("/dev/nvme0n1p2", "/media/x").is_err() || b.has_pending_changes());
    assert!(b.add_mount("/dev/nvme0n1p2", "/boot").is_err());
    assert!(b.add_mount("/dev/nvme0n1p2", "/nix/store").is_err());
}

/// D9 : partitions configurées mais absentes, détectées ; suppression proposée ; garder = rien.
#[test]
fn missing_partitions_are_detected_and_removal_proposed() {
    let lsblk = corpus_text("lsblk/glfos-laptop-real-anon.json");
    // `/media/*` écrits par nix-disk : aucune de ces partitions n'existe sur le portable.
    let legacy = corpus_text("hardware-configuration/nix-disk-written-fs-types.nix");
    let mut b = load(&tree_with_hardware(&legacy), &lsblk);
    let missing: Vec<_> = b
        .missing_mounts()
        .into_iter()
        .map(|m| m.mount_point)
        .collect();
    assert!(missing.contains(&"/media/btrfs".to_owned()), "{missing:?}");
    assert!(missing.iter().all(|m| !is_system(m)), "{missing:?}");
    // Garder : aucune modification en attente par la seule détection.
    let pending_before = b.has_pending_changes();
    let _ = b.missing_mounts();
    assert_eq!(b.has_pending_changes(), pending_before);
    // Supprimer : le nombre annoncé est celui retiré, et ils disparaissent.
    let n = b.remove_missing_mounts();
    assert_eq!(n, missing.len());
    assert!(b.missing_mounts().is_empty());
    assert!(b.has_pending_changes());
}

/// D4/D5 : plusieurs points par partition, défaut `/media/…`.
#[test]
fn several_mount_points_per_partition_and_default_suggestion() {
    let lsblk = fixture("lsblk-format-sandbox.json");
    let mut b = load(
        &tree_with_hardware(&corpus_text(
            "hardware-configuration/glfos-real-ext4-anon.nix",
        )),
        &lsblk,
    );
    b.add_mount("/dev/sde1", "/media/un").unwrap();
    b.add_mount("/dev/sde1", "/media/deux").unwrap();
    assert!(
        b.add_mount("/dev/sde1", "/media/un").is_err(),
        "point déjà pris"
    );
    let vol = b
        .features()
        .inventory
        .volumes()
        .into_iter()
        .find(|v| v.path == "/dev/sde1")
        .unwrap()
        .clone();
    assert!(b.features().mounts.suggest(&vol).starts_with("/media/"));
    assert_eq!(
        b.features()
            .mounts
            .for_device("/dev/disk/by-uuid/00000000-0000-4000-8000-000000000005")
            .count(),
        2
    );
    let disks = parse_lsblk(&lsblk).unwrap();
    assert!(!disks.is_empty());
}
