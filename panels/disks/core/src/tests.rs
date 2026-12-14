//! Tests internes du panneau : contrat de base de `PanelBackend` (§4.3) et
//! migration de `hardware-configuration.nix`, sans E/S. Les tests boîte noire
//! du panneau vont dans `core/tests/<fonctionnalité>/` (équipe Tests).

use super::*;
use glfos_core::SystemPaths;
use glfos_panel_api::ExpectedFile;

use inventory::infrastructure::FailingSource;

fn ports(mode: RunMode) -> Ports {
    let mut ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
    ports.mode = mode;
    ports
}

/// Backend chargé avec les données factices du mode `--demo`.
fn loaded() -> Backend {
    let mut backend = backend(&ports(RunMode::Demo));
    let data = backend.load_job()().unwrap();
    backend.on_loaded(data).unwrap();
    backend
}

fn demo_backend() -> Backend {
    DisksBackend::with_parts(
        ports(RunMode::System),
        Arc::new(StaticSource(files::DEMO_LSBLK.to_owned())),
        Arc::new(DemoFormatter::default()),
    )
}

/// Backend chargé à partir de contenus de fichiers donnés.
fn loaded_from(settings: Option<&str>, nix: Option<&str>, hardware: Option<&str>) -> Backend {
    let mut snapshot = files::demo_snapshot(&SystemPaths::under_root("/nonexistent")).unwrap();
    for (file, content) in [
        (&mut snapshot.settings, settings),
        (&mut snapshot.nix, nix),
        (&mut snapshot.hardware, hardware),
    ] {
        file.content = content.map(|c| c.as_bytes().to_vec());
        file.expected = ExpectedFile::from_content(file.content.as_deref());
    }
    let mut backend = demo_backend();
    backend.on_loaded(Loaded::new(snapshot)).unwrap();
    backend
}

fn written(contribution: &Contribution, name: &str) -> String {
    contribution
        .files
        .iter()
        .find_map(|op| match op {
            FileOp::Write { path, content, .. } if path.as_str().ends_with(name) => {
                Some(content.clone())
            }
            _ => None,
        })
        .unwrap()
}

const HARDWARE: &str = "{ config, lib, pkgs, modulesPath, ... }:\n\n{\n  imports = [ (modulesPath + \"/installer/scan/not-detected.nix\") ];\n\n  fileSystems.\"/\" =\n    { device = \"/dev/disk/by-uuid/00000000-0000-4000-8000-0000000000a1\";\n      fsType = \"ext4\";\n    };\n\n  fileSystems.\"/boot\" =\n    { device = \"/dev/disk/by-uuid/AAAA-0001\";\n      fsType = \"vfat\";\n    };\n\n  fileSystems.\"/media/data\" = {\n    device = \"/dev/disk/by-uuid/00000000-0000-4000-8000-000000000f11\";\n    fsType = \"ext4\";\n    options = [ \"defaults\" \"nofail\" \"x-gvfs-show\" ];\n  };\n  fileSystems.\"/home\".device = \"/dev/disk/by-label/home\";\n  fileSystems.\"/home\".fsType = \"btrfs\";\n\n  swapDevices = [ ];\n}\n";

#[test]
fn descriptor_is_valid() {
    DESCRIPTOR.check().unwrap();
    assert_eq!(descriptor().id, "disks");
    assert_eq!(privileged_handler().unwrap().panel_id(), "disks");
}

#[test]
fn not_loaded_refuses_to_contribute() {
    let backend = demo_backend();
    assert!(!backend.has_pending_changes());
    assert_eq!(backend.contribution().unwrap_err(), PanelError::NotLoaded);
}

#[test]
fn demo_is_ready_and_clean() {
    let backend = loaded();
    assert!(backend.is_ready());
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    assert!(backend.migrations().is_empty());
    assert!(backend.contribution().unwrap().is_empty());
    assert_eq!(backend.features().inventory.disks().len(), 5);
    assert_eq!(backend.features().mounts.items().len(), 4);
    let missing = backend.missing_mounts();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].mount_point, "/media/ancien-disque");
}

#[test]
fn removing_missing_mounts_writes_both_files() {
    let mut backend = loaded();
    assert_eq!(backend.remove_missing_mounts(), 1);
    assert!(backend.has_pending_changes());
    let c = backend.contribution().unwrap();
    assert_eq!(c.rebuild, RebuildMode::Switch);
    let nix = written(&c, "disks.nix");
    assert!(!nix.contains("ancien-disque"));
    assert!(nix.contains("/media/jeux"));
    assert!(written(&c, "settings.json").contains("\"sha256\""));
    backend.discard();
    assert!(!backend.has_pending_changes());
}

#[test]
fn adding_a_mount_goes_through_the_inventory() {
    let mut backend = loaded();
    backend.add_mount("/dev/sdd1", "/media/ssd").unwrap();
    assert!(backend.add_mount("/dev/sdd1", "/media/ssd").is_err());
    assert!(backend.add_mount("/dev/nvme0n1p2", "/media/x").is_err());
    assert!(backend.add_mount("/dev/nope", "/media/y").is_err());
    let summary = backend.pending_summary();
    assert_eq!(summary.len(), 1);
    assert_eq!(summary[0].kind, ChangeKind::Added);
    let nix = written(&backend.contribution().unwrap(), "disks.nix");
    assert!(nix.contains("/media/ssd"), "{nix}");
}

#[test]
fn lsblk_failure_degrades_instead_of_showing_no_disk() {
    let mut backend = DisksBackend::with_parts(
        ports(RunMode::System),
        Arc::new(FailingSource("lsblk: boom".into())),
        Arc::new(DemoFormatter::default()),
    );
    let mut fs = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
    fs.mode = RunMode::System;
    // La LoadJob échoue : le panneau passe en Degraded.
    let job = backend.load_job();
    let err = job().unwrap_err();
    backend.on_load_failed(err);
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(backend.contribution().is_err());
    assert!(backend.features().inventory.disks().is_empty());
}

#[test]
fn hand_edited_disks_nix_is_taken_over_or_refused() {
    let base = loaded();
    let State::Ready(ready) = &base.state else {
        unreachable!()
    };
    let settings = String::from_utf8(ready.snapshot.settings.content.clone().unwrap()).unwrap();
    let nix = String::from_utf8(ready.snapshot.nix.content.clone().unwrap()).unwrap();
    // Montage ajouté à la main.
    let edited = nix.replace(
        "fileSystems = {",
        "fileSystems = {\n    \"/media/extra\" = { device = \"/dev/disk/by-uuid/x\"; fsType = \"ext4\"; };",
    );
    assert_ne!(edited, nix);
    let backend = loaded_from(Some(&settings), Some(&edited), None);
    assert!(backend.is_ready(), "{:?}", backend.health());
    assert_eq!(backend.features().mounts.items().len(), 5);
    assert!(backend.has_pending_changes());
    // Option inconnue : rien n'est écrasé.
    let unknown = nix.replace(
        "fileSystems = {",
        "networking.hostName = \"x\";\n  fileSystems = {",
    );
    assert_ne!(unknown, nix);
    let backend = loaded_from(Some(&settings), Some(&unknown), None);
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    // Simple reformatage : régénéré.
    let backend = loaded_from(Some(&settings), Some(&format!("{nix}\n\n")), None);
    assert!(backend.is_ready());
    assert!(backend.has_pending_changes());
    assert!(!Feature::has_pending_changes(&backend.features().mounts));
}

#[test]
fn migration_proposes_every_non_system_mount() {
    let backend = loaded_from(None, None, Some(HARDWARE));
    assert!(backend.is_ready());
    let migrations = backend.migrations();
    assert_eq!(migrations.len(), 1);
    let items = migrations[0].items();
    let ids: Vec<_> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["/media/data", "/home"]);
    assert!(items.iter().all(|i| i.optional));
    // Les montages sont visibles et rien d'autre n'est écrit par le panneau.
    assert_eq!(backend.features().mounts.items().len(), 2);
    let c = backend.contribution().unwrap();
    assert!(c.files.is_empty() && c.rebuild == RebuildMode::Switch);
    assert!(backend.has_pending_changes());
    assert_eq!(backend.pending_summary()[0].kind, ChangeKind::Migration);
}

#[test]
fn migration_removes_blocks_and_writes_the_module() {
    let backend = loaded_from(None, None, Some(HARDWARE));
    let ops = backend.migrations()[0].operations(&[]).unwrap();
    let nix = written(
        &Contribution {
            files: ops.clone(),
            ..Contribution::empty()
        },
        "disks.nix",
    );
    assert!(
        nix.contains("/media/data") && nix.contains("/home"),
        "{nix}"
    );
    let removed: Vec<_> = ops
        .iter()
        .filter_map(|op| match op {
            FileOp::RemoveBlock { block, path, .. } => {
                assert_eq!(path.as_str(), "hardware-configuration.nix");
                Some(block.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        removed,
        ["fileSystems.\"/media/data\"", "fileSystems.\"/home\""]
    );
    // Retrait réel : le reste du fichier est conservé à l'octet près.
    let mut text = HARDWARE.to_owned();
    for mp in ["/media/data", "/home"] {
        text = glfos_nix::blocks::remove_file_systems(&text, &[mp]).unwrap();
    }
    assert!(text.contains("fileSystems.\"/boot\""));
    assert!(text.contains("swapDevices = [ ];"));
    assert!(!text.contains("/media/data") && !text.contains("by-label/home"));
}

#[test]
fn an_unchecked_mount_stays_in_hardware_configuration() {
    let backend = loaded_from(None, None, Some(HARDWARE));
    let ops = backend.migrations()[0]
        .operations(&["/home".to_owned()])
        .unwrap();
    let nix = written(
        &Contribution {
            files: ops.clone(),
            ..Contribution::empty()
        },
        "disks.nix",
    );
    assert!(
        nix.contains("/media/data") && !nix.contains("/home"),
        "{nix}"
    );
    let removed = ops
        .iter()
        .filter(|op| matches!(op, FileOp::RemoveBlock { .. }))
        .count();
    assert_eq!(removed, 1);
}

#[test]
fn migration_follows_the_user_edits() {
    let mut backend = loaded_from(None, None, Some(HARDWARE));
    backend.add_mount("/dev/sdd1", "/media/ssd").unwrap();
    let ops = backend.migrations()[0].operations(&[]).unwrap();
    let nix = written(
        &Contribution {
            files: ops,
            ..Contribution::empty()
        },
        "disks.nix",
    );
    assert!(
        nix.contains("/media/ssd") && nix.contains("/media/data"),
        "{nix}"
    );
}

#[test]
fn system_only_hardware_configuration_has_nothing_to_migrate() {
    let system_only = "{ ... }:\n{\n  fileSystems.\"/\" = { device = \"/dev/a\"; fsType = \"ext4\"; };\n  fileSystems.\"/boot\" = { device = \"/dev/b\"; fsType = \"vfat\"; };\n}\n";
    let backend = loaded_from(None, None, Some(system_only));
    assert!(backend.is_ready());
    assert!(backend.migrations().is_empty());
    assert!(!backend.has_pending_changes());
}

#[test]
fn unreadable_hardware_configuration_is_reported_not_migrated() {
    let backend = loaded_from(None, None, Some("{ fileSystems = lib.mkForce { }; }"));
    assert!(backend.is_ready());
    assert!(backend.migrations().is_empty());
    assert!(backend
        .health()
        .iter()
        .any(|i| i.severity == Severity::Warning));
}

/// Suite de contrat de `panel-testkit` (§8.2), exécutée sur le panneau.
#[test]
fn contract_suite_passes() {
    use glfos_panel_testkit::contract::Outcome;

    let hardware = HARDWARE.replace("/home", "/srv/home");
    let suite = glfos_panel_testkit::ContractSuite::new(descriptor(), |ports: &Ports| {
        DisksBackend::with_parts(
            ports.clone(),
            Arc::new(StaticSource(files::DEMO_LSBLK.to_owned())),
            Arc::new(DemoFormatter::default()),
        )
    })
    .handler(privileged_handler())
    .edit(|b| {
        let _ = b.add_mount("/dev/sdd1", "/media/ssd");
    })
    .legacy(
        "nix-disk v0",
        glfos_panel_testkit::NixosTree::fresh_install()
            .with_file("hardware-configuration.nix", hardware.as_str()),
    )
    .debug_with(|b| Some(format!("{b:?}")));
    let report = suite.run_all();
    report.assert_passed();
    assert!(
        report.outcomes.iter().all(|(c, o)| *o == Outcome::Passed
            || format!("{c:?}") == "NoSecretLeak"
            || format!("{c:?}") == "Actions"),
        "{report}"
    );
}

/// Migration sur tous les `hardware-configuration.nix` du corpus : les montages
/// du système restent, le reste du fichier est conservé, le résultat se relit.
#[allow(clippy::disallowed_methods)] // test : lecture du corpus du dépôt
#[test]
fn migration_passes_on_the_whole_corpus() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/corpus/hardware-configuration");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "nix") {
            continue;
        }
        seen += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        let backend = loaded_from(None, None, Some(&text));
        assert!(backend.is_ready(), "{path:?}: {:?}", backend.health());
        let migrations = backend.migrations();
        let mut after = text.clone();
        for migration in &migrations {
            for op in migration.operations(&[]).unwrap() {
                if let FileOp::RemoveBlock { block, .. } = op {
                    let mp = block
                        .strip_prefix("fileSystems.\"")
                        .and_then(|b| b.strip_suffix('"'))
                        .unwrap();
                    assert!(!glfos_nix::blocks::is_system_mount(mp), "{path:?}: {mp}");
                    after = glfos_nix::blocks::remove_file_systems(&after, &[mp]).unwrap();
                }
            }
        }
        // Rien de système n'a bougé, et le résultat se relit sans candidat.
        let before_sys: Vec<_> = glfos_nix::blocks::file_systems(&text)
            .unwrap()
            .into_iter()
            .filter(|b| b.is_system())
            .map(|b| b.mount_point)
            .collect();
        let after_sys: Vec<_> = glfos_nix::blocks::file_systems(&after)
            .unwrap()
            .into_iter()
            .filter(|b| b.is_system())
            .map(|b| b.mount_point)
            .collect();
        assert_eq!(before_sys, after_sys, "{path:?}");
        let again = loaded_from(None, None, Some(&after));
        assert!(again.migrations().is_empty(), "{path:?}: not idempotent");
    }
    assert!(seen >= 5, "corpus not found");
}
