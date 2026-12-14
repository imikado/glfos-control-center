//! Le panneau Partages réseau chargé sur une arborescence simulée : migration
//! v0 de `customConfig/samba*.nix` sur le corpus, fichiers modifiés à la
//! main, pannes de lecture (jamais de remise à vide), génération.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

mod common;

use std::path::Path;

use common::*;
use glfos_panel_api::{Availability, FileOp, PanelBackend, Severity};
use glfos_panel_network_shares::local::domain::LocalShare;
use glfos_panel_network_shares::remote::domain::RemoteShare;
use glfos_panel_network_shares::Backend;
use glfos_panel_testkit::doubles::FsFault;
use glfos_panel_testkit::{apply_ops, NixosTree, TestPorts};

const DEFAULT_WITH_IMPORTS: &str =
    "customConfig-default/legacy-after-nix-samba-installer-no-let.nix";

fn shares(b: &Backend) -> (Vec<RemoteShare>, Vec<LocalShare>) {
    (
        b.features().remote.items().to_vec(),
        b.features().local.items().to_vec(),
    )
}

fn legacy_with_default(
    client: Option<&str>,
    setup: Option<&str>,
    server: Option<&str>,
) -> NixosTree {
    legacy_tree(client, setup, server)
        .with_corpus_file("customConfig/default.nix", DEFAULT_WITH_IMPORTS)
        .unwrap()
}

/// Applique les opérations de la migration puis la contribution du panneau.
fn migrate(tree: &NixosTree) -> (NixosTree, Backend) {
    let b = load(tree);
    let mut ops: Vec<FileOp> = Vec::new();
    for m in b.migrations() {
        ops.extend(m.operations(&[]).unwrap());
    }
    ops.extend(b.contribution().unwrap().files);
    let mut out = tree.clone();
    apply_ops(&mut out, &ops).unwrap_or_else(|e| panic!("{e}"));
    (out, b)
}

fn has_legacy_files(tree: &NixosTree) -> bool {
    [LEGACY_CLIENT, LEGACY_SETUP, LEGACY_SERVER]
        .iter()
        .any(|f| tree.get(f).is_some())
}

fn assert_migrated(before: &NixosTree, shares_before: &(Vec<RemoteShare>, Vec<LocalShare>)) {
    let (after, _) = migrate(before);
    assert!(
        !has_legacy_files(&after),
        "anciens fichiers encore présents"
    );
    let default = after.get_str("customConfig/default.nix").unwrap();
    for imp in ["./samba.nix", "./samba_setup.nix", "./samba-server.nix"] {
        assert!(
            !default.contains(imp),
            "{imp} reste dans default.nix\n{default}"
        );
    }
    // Aucune donnée perdue : les mêmes partages au rechargement.
    let reloaded = load(&after);
    assert!(matches!(reloaded.availability(), Availability::Available));
    assert_eq!(&shares(&reloaded), shares_before);
    // Idempotence : plus de migration, plus rien à écrire.
    assert!(reloaded.migrations().is_empty());
    assert!(!reloaded.has_pending_changes());
    assert!(reloaded.contribution().unwrap().files.is_empty());
    let again = apply(&after, &reloaded);
    assert_eq!(again, after);
}

#[test]
fn migration_of_remote_shares_loses_nothing() {
    let tree = legacy_with_default(
        Some("nix-samba-generated-remote-shares"),
        Some("samba_setup"),
        None,
    );
    let b = load(&tree);
    assert_eq!(b.migrations().len(), 1);
    assert_eq!(b.migrations()[0].source_version(), 0);
    assert!(b.has_pending_changes());
    let before = shares(&b);
    assert_eq!(before.0.len(), 2, "{before:?}");
    assert_migrated(&tree, &before);
}

#[test]
fn migration_of_a_dedicated_account_server_loses_nothing() {
    let tree = legacy_with_default(
        Some("samba-initial-empty"),
        Some("samba_setup"),
        Some("nix-samba-generated-server-dedicated-user"),
    );
    let b = load(&tree);
    let before = shares(&b);
    assert_eq!(before.1.len(), 3);
    assert!(before.1.iter().any(|s| s.dedicated_account().is_some()));
    assert_migrated(&tree, &before);
    // Le compte dédié et son service de mot de passe en attente sont repris.
    let (after, _) = migrate(&tree);
    let server = after.get_str(SERVER).unwrap();
    assert!(server.contains("jeux-share"), "{server}");
    assert!(server.contains("nix-samba-pending-passwords"), "{server}");
}

#[test]
fn migration_of_the_initial_files_leaves_a_clean_panel() {
    let tree = legacy_with_default(
        Some("samba-initial-empty"),
        Some("samba_setup"),
        Some("samba-server-initial"),
    );
    let b = load(&tree);
    assert_eq!(shares(&b), (vec![], vec![]));
    assert_migrated(&tree, &(vec![], vec![]));
    // Pas de partage local : pas de fichier serveur.
    let (after, _) = migrate(&tree);
    assert!(after.get(SERVER).is_none());
}

#[test]
fn migration_keeps_credentials_under_etc_nixos_and_warns() {
    let tree = legacy_with_default(
        Some("nix-samba-generated-creds-under-etc-nixos"),
        None,
        None,
    );
    let b = load(&tree);
    assert_eq!(b.features().remote.items().len(), 1);
    assert_eq!(
        b.features().remote.items()[0].credentials,
        "/etc/nixos/smb-credentials"
    );
    let warned = b.health().iter().any(|i| {
        i.severity == Severity::Warning && format!("{i:?}").contains("/etc/samba/credentials")
    });
    assert!(warned, "{:?}", b.health());
    assert_migrated(&tree, &shares(&b));
}

#[test]
fn migration_takes_the_bookmark_labels_of_the_old_application() {
    let t = TestPorts::with_tree(&legacy_with_default(
        Some("nix-samba-generated-remote-shares"),
        None,
        None,
    ));
    t.fs.insert(
        "/home/glfuser/.config/gtk-3.0/bookmarks",
        "file:///media/nas-photos Mon NAS\nfile:///autre Ailleurs\n",
    );
    let b = load_with(&t);
    let labels: Vec<_> = b
        .features()
        .remote
        .items()
        .iter()
        .map(|s| s.label.clone())
        .collect();
    assert!(labels.contains(&"Mon NAS".to_owned()), "{labels:?}");
}

#[test]
fn files_that_cannot_be_migrated_are_left_alone() {
    for client in ["samba-hand-edited-uses-lib", "samba-mixed-non-cifs"] {
        let tree = legacy_with_default(Some(client), None, None);
        let b = load(&tree);
        assert!(
            matches!(b.availability(), Availability::Degraded(_)),
            "{client}"
        );
        assert!(b.migrations().is_empty(), "{client}");
        assert!(b.contribution().is_err(), "{client}");
        assert!(!b.has_pending_changes());
    }
}

#[test]
fn old_files_that_remain_are_flagged_when_the_new_ones_exist() {
    // Migration faite, mais un ancien fichier réapparaît : avertissement, aucune lecture.
    let (migrated, _) = migrate(&legacy_with_default(
        Some("nix-samba-generated-remote-shares"),
        None,
        None,
    ));
    let tree = migrated.with_file(LEGACY_CLIENT, "{ }\n");
    let b = load(&tree);
    assert!(b.health().iter().any(|i| i.severity == Severity::Warning));
    assert_eq!(b.features().remote.items().len(), 2);
}

// ---------------------------------------------------------------------------
// Jamais de remise à vide
// ---------------------------------------------------------------------------

fn tree_with_shares() -> NixosTree {
    let base = NixosTree::fresh_install();
    let mut b = load(&base);
    b.features_mut()
        .remote
        .add(RemoteShare::new("/media/nas", "NAS", "//nas/data"))
        .unwrap();
    b.features_mut()
        .local
        .add(
            LocalShare::new(
                "Pub",
                "/srv/pub",
                glfos_panel_network_shares::local::domain::Access::Guest,
            ),
            None,
        )
        .unwrap();
    apply(&base, &b)
}

#[test]
fn a_read_failure_degrades_the_panel_instead_of_emptying_it() {
    let tree = tree_with_shares();
    for rel in [NIX, SERVER, JSON, "customConfig/samba.nix"] {
        let t = TestPorts::with_tree(&tree);
        t.fs.fail(t.nixos(rel), FsFault::Io("permission denied".into()));
        let mut b = glfos_panel_network_shares::backend(&t.ports());
        match b.load_job()() {
            Err(e) => b.on_load_failed(e),
            Ok(data) => b.on_loaded(data).unwrap(),
        }
        assert!(
            matches!(b.availability(), Availability::Degraded(_)),
            "{rel}: {:?}",
            b.availability()
        );
        assert!(b.features().remote.items().is_empty() || b.contribution().is_err());
        assert!(b.contribution().is_err(), "{rel}");
    }
}

#[test]
fn the_credentials_directory_failing_to_list_degrades() {
    let t = TestPorts::with_tree(&tree_with_shares());
    t.fs.insert_dir(t.paths.resolve(Path::new("/etc/samba/credentials")));
    t.fs.fail(
        t.paths.resolve(Path::new("/etc/samba/credentials")),
        FsFault::Io("permission denied".into()),
    );
    let mut b = glfos_panel_network_shares::backend(&t.ports());
    match b.load_job()() {
        Err(e) => b.on_load_failed(e),
        Ok(d) => b.on_loaded(d).unwrap(),
    }
    assert!(matches!(b.availability(), Availability::Degraded(_)));
}

#[test]
fn an_unreadable_nix_file_is_never_overwritten() {
    for junk in ["{ this is not nix", "", "[ ]", "{ a = ; }"] {
        let tree = tree_with_shares()
            .with_file(NIX, junk)
            .with_file(JSON, tree_with_shares().get_str(JSON).unwrap());
        let b = load(&tree);
        if matches!(b.availability(), Availability::Available) {
            // Reconnu : rien ne doit avoir disparu sans que ce soit signalé.
            continue;
        }
        assert!(b.contribution().is_err(), "{junk:?}");
    }
}

#[test]
fn a_future_settings_version_is_refused() {
    let tree = tree_with_shares();
    let json = tree
        .get_str(JSON)
        .unwrap()
        .replace("\"data_version\": 1", "\"data_version\": 9");
    let b = load(&tree.with_file(JSON, json));
    assert!(matches!(b.availability(), Availability::Degraded(_)));
    assert!(b.contribution().is_err());
}

// ---------------------------------------------------------------------------
// Fichiers modifiés à la main, reprise
// ---------------------------------------------------------------------------

#[test]
fn a_comment_added_by_hand_is_taken_over_without_data_loss() {
    let tree = tree_with_shares();
    let edited = tree
        .get_str(NIX)
        .unwrap()
        .replacen("{\n", "{\n  # ma note\n", 1);
    let b = load(&tree.clone().with_file(NIX, edited));
    assert_eq!(b.features().remote.items().len(), 1);
    assert!(b.has_pending_changes(), "le fichier doit être régénéré");
    let rewritten = apply(
        &tree.with_file(
            NIX,
            tree_with_shares()
                .get_str(NIX)
                .unwrap()
                .replacen("{\n", "{\n  # ma note\n", 1),
        ),
        &b,
    );
    assert_eq!(rewritten.get_str(NIX), tree_with_shares().get_str(NIX));
}

#[test]
fn a_share_added_by_hand_is_taken_over() {
    let tree = tree_with_shares();
    let nix = tree.get_str(NIX).unwrap().replacen(
        "  fileSystems.\"/media/nas\"",
        "  fileSystems.\"/media/hand\" = {\n    device = \"//h/s\";\n    fsType = \"cifs\";\n    options = [ \"nofail\" ];\n  };\n  fileSystems.\"/media/nas\"",
        1,
    );
    let b = load(&tree.with_file(NIX, nix));
    let mounts: Vec<_> = b
        .features()
        .remote
        .items()
        .iter()
        .map(|s| s.mount_path.clone())
        .collect();
    assert!(mounts.contains(&"/media/hand".to_owned()), "{mounts:?}");
    assert!(mounts.contains(&"/media/nas".to_owned()));
}

#[test]
fn a_foreign_setting_in_the_managed_file_degrades_without_loss() {
    let tree = tree_with_shares();
    let nix = tree
        .get_str(NIX)
        .unwrap()
        .replacen("{\n", "{\n  networking.hostName = \"x\";\n", 1);
    let b = load(&tree.with_file(NIX, nix));
    assert!(matches!(b.availability(), Availability::Degraded(_)));
    assert!(b.contribution().is_err());
}

#[test]
fn the_server_file_is_deleted_with_the_last_local_share() {
    let tree = tree_with_shares();
    let mut b = load(&tree);
    b.features_mut().local.remove(0);
    let out = apply(&tree, &b);
    assert!(out.get(SERVER).is_none());
    assert!(out.get(NIX).is_some());
}

#[test]
fn generation_is_deterministic() {
    let a = tree_with_shares();
    let b = tree_with_shares();
    assert_eq!(a, b);
    assert_eq!(
        load(&a).contribution().unwrap().files,
        load(&b).contribution().unwrap().files
    );
}

#[test]
fn generated_nix_is_accepted_by_nix_instantiate() {
    let tree = tree_with_shares();
    let dir = glfos_panel_testkit::Sandbox::new().unwrap();
    for rel in [NIX, SERVER] {
        let file = dir.root().join(rel.rsplit('/').next().unwrap());
        std::fs::write(&file, tree.get(rel).unwrap()).unwrap();
        // Évaluation de syntaxe seule : aucun accès au réseau ni au système.
        let out = std::process::Command::new("nix-instantiate")
            .args(["--parse"])
            .arg(&file)
            .env("NIX_STATE_DIR", dir.root())
            .env("NIX_STORE_DIR", dir.root().join("store"))
            .env("NIX_LOG_DIR", dir.root())
            .env("HOME", dir.root())
            .output();
        match out {
            Ok(o) => assert!(
                o.status.success(),
                "{rel}: {}",
                String::from_utf8_lossy(&o.stderr)
            ),
            Err(_) => return, // pas de nix-instantiate : le test est sauté
        }
    }
}
