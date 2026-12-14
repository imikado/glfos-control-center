//! Migration v0 de `hardware-configuration.nix` vers `disks.nix` (§4.6) sur tout le corpus.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;
use std::collections::BTreeMap;

use common::*;
use glfos_panel_api::{Availability, FileOp, PanelBackend};
use glfos_panel_disks::nix::reader::read_mounts;
use glfos_panel_disks::shared::MountEntry;
use glfos_panel_testkit::{apply_ops, NixosTree};

fn lsblk() -> String {
    fixture("lsblk-nvme-btrfs-subvolumes.json")
}

/// Texte sans aucun bloc `fileSystems` : sert à comparer « le reste du fichier » à l'octet près.
fn without_file_systems(text: &str) -> String {
    let points: Vec<String> = glfos_nix::blocks::file_systems(text)
        .unwrap()
        .into_iter()
        .map(|b| b.mount_point)
        .collect();
    let refs: Vec<&str> = points.iter().map(String::as_str).collect();
    glfos_nix::blocks::remove_file_systems(text, &refs).unwrap()
}

/// Applique la migration (montages décochés = `excluded`), renvoie l'arbre et le backend rechargé.
fn migrate(text: &str, excluded: &[String]) -> (NixosTree, Vec<FileOp>) {
    let mut tree = tree_with_hardware(text);
    let b = load(&tree, &lsblk());
    let migs = b.migrations();
    assert_eq!(migs.len(), 1, "migration v0 non proposée");
    let mut ops = migs[0].operations(excluded).unwrap();
    ops.extend(b.contribution().unwrap().files);
    apply_ops(&mut tree, &ops).unwrap();
    (tree, ops)
}

fn migratable(text: &str) -> bool {
    !load(&tree_with_hardware(text), &lsblk())
        .migrations()
        .is_empty()
}

#[test]
fn every_corpus_file_loads_ready() {
    for name in corpus_hardware() {
        let b = load(
            &tree_with_hardware(&corpus_text(&format!("hardware-configuration/{name}.nix"))),
            &lsblk(),
        );
        assert!(b.is_ready(), "{name}: {:?}", b.health());
    }
}

#[test]
fn system_mounts_never_move_and_the_rest_is_byte_identical() {
    let mut seen = 0;
    for name in corpus_hardware() {
        let text = corpus_text(&format!("hardware-configuration/{name}.nix"));
        if !migratable(&text) {
            continue;
        }
        seen += 1;
        let (tree, ops) = migrate(&text, &[]);
        let after = tree.get_str(LEGACY).unwrap();
        // Seuls des RemoveBlock touchent hardware-configuration.nix, jamais un point critique.
        for op in &ops {
            if let FileOp::RemoveBlock { block, path, .. } = op {
                assert_eq!(path.as_str(), LEGACY);
                let mp = glfos_panel_testkit::apply::mount_point_of_block(block).unwrap();
                assert!(!is_system(mp), "{name}: {mp} déplacé");
            }
        }
        // Montages du système : toujours présents, bloc identique.
        let (before_sys, _) = mounts_of(&text);
        let (after_all, after_unsupported) = mounts_of(&after);
        for (mp, entry) in before_sys.iter().filter(|(mp, _)| is_system(mp)) {
            assert_eq!(after_all.get(mp), Some(entry), "{name}: {mp}");
        }
        // Le reste du fichier est conservé à l'octet près.
        assert_eq!(
            without_file_systems(&text),
            without_file_systems(&after),
            "{name}"
        );
        // Chaque ligne restante vient de l'original, dans l'ordre.
        let mut it = text.lines();
        for line in after.lines() {
            assert!(
                it.any(|l| l == line),
                "{name}: ligne ajoutée ou déplacée : {line:?}"
            );
        }
        let _ = after_unsupported;
    }
    assert!(seen >= 5, "trop peu de fichiers migrables : {seen}");
}

#[test]
fn nothing_is_lost_semantically() {
    for name in corpus_hardware() {
        let text = corpus_text(&format!("hardware-configuration/{name}.nix"));
        if !migratable(&text) {
            continue;
        }
        let (before, before_unsupported) = mounts_of(&text);
        let (tree, _) = migrate(&text, &[]);
        let (kept, kept_unsupported) = mounts_of(&tree.get_str(LEGACY).unwrap());
        let moved = read_mounts(&tree.get_str(NIX).unwrap()).unwrap();
        let mut all: BTreeMap<String, MountEntry> = kept;
        for m in moved {
            assert!(
                all.insert(m.mount_point.clone(), m).is_none(),
                "{name}: monté deux fois (reste et disks.nix)"
            );
        }
        assert_eq!(all, before, "{name}");
        assert_eq!(
            kept_unsupported.len(),
            before_unsupported.len(),
            "{name}: bloc non reconnu déplacé"
        );
        // settings.json écrit avec la même liste.
        let json: serde_json::Value = serde_json::from_slice(tree.get(JSON).unwrap()).unwrap();
        assert!(json.to_string().contains("mounts"), "{name}");
        glfos_nix::validate::check_syntax(&tree.get_str(NIX).unwrap()).unwrap();
        glfos_nix::validate::check_syntax(&tree.get_str(LEGACY).unwrap()).unwrap();
    }
}

#[test]
fn an_unchecked_mount_stays_in_place() {
    for name in corpus_hardware() {
        let text = corpus_text(&format!("hardware-configuration/{name}.nix"));
        if !migratable(&text) {
            continue;
        }
        let b = load(&tree_with_hardware(&text), &lsblk());
        let items: Vec<String> = b.migrations()[0]
            .items()
            .into_iter()
            .map(|i| i.id)
            .collect();
        assert!(!items.is_empty());
        for id in &items {
            let (tree, _) = migrate(&text, std::slice::from_ref(id));
            let (kept, _) = mounts_of(&tree.get_str(LEGACY).unwrap());
            assert!(kept.contains_key(id), "{name}: {id} décoché mais retiré");
            let moved = read_mounts(&tree.get_str(NIX).unwrap()).unwrap();
            assert!(
                moved.iter().all(|m| &m.mount_point != id),
                "{name}: {id} décoché mais migré"
            );
            // Un montage décoché n'est pas reproposé : settings.json existe désormais.
            let again = load(&tree, &lsblk());
            assert!(
                again.migrations().is_empty(),
                "{name}: remigration proposée"
            );
            assert!(again.is_ready());
        }
    }
}

#[test]
fn migration_is_idempotent() {
    for name in corpus_hardware() {
        let text = corpus_text(&format!("hardware-configuration/{name}.nix"));
        if !migratable(&text) {
            continue;
        }
        let (tree, _) = migrate(&text, &[]);
        let again = load(&tree, &lsblk());
        assert!(again.migrations().is_empty(), "{name}");
        assert!(
            matches!(again.availability(), Availability::Available),
            "{name}"
        );
        // Rechargé, rien n'est à écrire : ni modification, ni réécriture.
        assert!(!again.has_pending_changes(), "{name}");
        assert!(again.contribution().unwrap().files.is_empty(), "{name}");
    }
}

#[test]
fn a_hardware_configuration_with_only_system_mounts_has_nothing_to_migrate() {
    for name in ["glfos-real-ext4-anon", "luks-root"] {
        let text = corpus_text(&format!("hardware-configuration/{name}.nix"));
        let (m, _) = mounts_of(&text);
        let b = load(&tree_with_hardware(&text), &lsblk());
        assert_eq!(
            b.migrations().is_empty(),
            m.keys().all(|mp| is_system(mp)),
            "{name}"
        );
    }
}

#[test]
fn unknown_forms_stay_in_place_and_are_reported() {
    let text = "{ ... }:\n{\n  fileSystems.\"/data\" = { device = \"/dev/sdb1\"; fsType = \"ext4\"; neededForBoot = true; };\n  fileSystems.\"/ok\" = { device = \"/dev/sdc1\"; fsType = \"ext4\"; };\n}\n";
    let b = load(&tree_with_hardware(text), &lsblk());
    assert!(b.is_ready());
    let ids: Vec<_> = b
        .migrations()
        .iter()
        .flat_map(|m| m.items())
        .map(|i| i.id)
        .collect();
    assert_eq!(ids, ["/ok"]);
    assert!(
        b.health()
            .iter()
            .any(|i| format!("{i:?}").contains("/data")),
        "bloc non repris non signalé : {:?}",
        b.health()
    );
}

#[test]
fn unreadable_file_is_not_migrated_and_left_intact() {
    for text in [
        "{ fileSystems = lib.mkForce { }; }",
        "{ this is not nix",
        "",
    ] {
        let tree = tree_with_hardware(text);
        let b = load(&tree, &lsblk());
        assert!(b.migrations().is_empty(), "{text:?}");
        assert!(b.contribution().map(|c| c.files.is_empty()).unwrap_or(true));
        assert_eq!(tree.get_str(LEGACY).unwrap(), text);
    }
}

/// `disks.nix` + reste = même configuration : évaluation Nix, si `nix-instantiate` est disponible
/// sans toucher au store (`--store dummy://`).
#[test]
fn nix_evaluation_gives_the_same_file_systems() {
    let which = std::process::Command::new("nix-instantiate")
        .arg("--version")
        .output();
    if which.is_err() {
        eprintln!("nix-instantiate absent : test sauté");
        return;
    }
    let tmp = glfos_panel_testkit::Sandbox::new().unwrap();
    let eval = |file: &std::path::Path| -> Option<serde_json::Value> {
        let expr = format!(
            "let lib = {{ mkDefault = x: x; mkForce = x: x; }}; \
             m = import {} {{ config = {{ hardware.enableRedistributableFirmware = false; }}; inherit lib; pkgs = {{}}; modulesPath = \"/m\"; }}; \
             in m.fileSystems or {{}}",
            file.display()
        );
        let out = std::process::Command::new("nix-instantiate")
            .args([
                "--eval", "--strict", "--json", "--store", "dummy://", "--option", "sandbox",
                "false", "-E", &expr,
            ])
            .env("NIX_STATE_DIR", tmp.root().join("state"))
            .env("NIX_LOG_DIR", tmp.root().join("log"))
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| serde_json::from_slice(&out.stdout).unwrap())
    };
    let mut compared = 0;
    for name in corpus_hardware() {
        let text = corpus_text(&format!("hardware-configuration/{name}.nix"));
        if !migratable(&text) {
            continue;
        }
        let (tree, _) = migrate(&text, &[]);
        let dir = tmp.root().join(&name);
        std::fs::create_dir_all(&dir).unwrap();
        let (orig, rest, disks) = (dir.join("o.nix"), dir.join("r.nix"), dir.join("d.nix"));
        std::fs::write(&orig, &text).unwrap();
        std::fs::write(&rest, tree.get_str(LEGACY).unwrap()).unwrap();
        std::fs::write(&disks, tree.get_str(NIX).unwrap()).unwrap();
        let (Some(a), Some(r), Some(d)) = (eval(&orig), eval(&rest), eval(&disks)) else {
            eprintln!("{name}: évaluation impossible, sauté");
            continue;
        };
        let mut merged = r.as_object().unwrap().clone();
        for (k, v) in d.as_object().unwrap() {
            assert!(
                merged.insert(k.clone(), v.clone()).is_none(),
                "{name}: {k} défini deux fois"
            );
        }
        // Les options vides ne sont pas écrites (écart voulu) : on les ignore des deux côtés.
        let norm = |v: &serde_json::Value| {
            let mut v = v.clone();
            for e in v.as_object_mut().unwrap().values_mut() {
                if e.get("options")
                    .is_some_and(|o| o.as_array().is_some_and(Vec::is_empty))
                {
                    e.as_object_mut().unwrap().remove("options");
                }
            }
            v
        };
        assert_eq!(norm(&a), norm(&serde_json::Value::Object(merged)), "{name}");
        compared += 1;
    }
    eprintln!("{compared} fichiers comparés par évaluation");
}
