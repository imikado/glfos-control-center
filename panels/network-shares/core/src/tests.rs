//! Tests internes du backend : contrat de base de `PanelBackend` (§4.3), sans
//! E/S. Les tests boîte noire vont dans `core/tests/` (TEST-12).

use super::*;
use glfos_core::SystemPaths;
use glfos_panel_api::ExpectedFile;
use glfos_panel_api::SecretStore;
use local::domain::Access;

fn ports(mode: RunMode) -> Ports {
    let mut ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
    ports.mode = mode;
    ports
}

fn loaded() -> Backend {
    let mut backend = backend(&ports(RunMode::Demo));
    let data = backend.load_job()().unwrap();
    backend.on_loaded(data).unwrap();
    backend
}

fn set(file: &mut ReadFile, content: Option<&str>) {
    file.content = content.map(|c| c.as_bytes().to_vec());
    file.expected = ExpectedFile::from_content(file.content.as_deref());
}

/// Backend chargé à partir d'un instantané factice dont on remplace des fichiers.
fn loaded_with(edit: impl FnOnce(&mut Snapshot)) -> Backend {
    let mut snapshot = files::demo_snapshot(&SystemPaths::under_root("/nonexistent")).unwrap();
    edit(&mut snapshot);
    let mut backend = backend(&ports(RunMode::System));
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

#[test]
fn descriptor_is_valid() {
    DESCRIPTOR.check().unwrap();
    assert_eq!(descriptor().id, "network-shares");
    assert!(privileged_handler().is_some());
}

#[test]
fn not_loaded_refuses_to_contribute() {
    let backend = backend(&ports(RunMode::System));
    assert_eq!(backend.contribution().unwrap_err(), PanelError::NotLoaded);
}

#[test]
fn demo_is_loaded_with_nothing_to_apply() {
    let backend = loaded();
    assert_eq!(backend.availability(), Availability::Available);
    assert_eq!(backend.features().remote.items().len(), 3);
    assert_eq!(backend.features().local.items().len(), 3);
    assert!(!backend.has_pending_changes());
    assert!(backend.contribution().unwrap().is_empty());
    assert!(backend.migrations().is_empty());
}

#[test]
fn adding_a_dedicated_share_produces_files_actions_and_secrets() {
    let mut backend = loaded();
    let account = SambaUser::new("docs").unwrap();
    let share = LocalShare::new("Docs", "/srv/docs", Access::Dedicated { account });
    backend
        .features_mut()
        .local
        .add(share, Some(SecretString::from("hunter2".to_owned())))
        .unwrap();
    backend.features_mut().local.remove(2); // le compte « jeux-share » disparaît
    let c = backend.contribution().unwrap();
    assert_eq!(c.rebuild, RebuildMode::Boot);
    assert_eq!(c.secrets.len(), 1);
    assert_eq!(c.secrets[0].id().as_str(), "samba:docs");
    let kinds: Vec<_> = c
        .actions
        .iter()
        .map(|a| a["type"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(kinds, ["remove_samba_account", "set_samba_password"]);
    // Aucun secret dans le plan ni dans les fichiers.
    let all = format!("{:?}{}", c.actions, written(&c, "samba-server.nix"));
    assert!(!all.contains("hunter2"));
    assert!(written(&c, "settings.json").find("hunter2").is_none());
    // Chaque action passe le handler.
    let mut store = SecretStore::default();
    for s in &c.secrets {
        store.insert(s.clone());
    }
    for action in &c.actions {
        NetworkSharesHandler.parse(action, &store).unwrap();
    }
}

#[test]
fn removing_the_last_local_share_deletes_the_server_file() {
    let mut backend = loaded();
    while backend.features_mut().local.remove(0).is_some() {}
    let c = backend.contribution().unwrap();
    assert!(c.files.iter().any(
        |f| matches!(f, FileOp::Delete { path, .. } if path.as_str().ends_with("samba-server.nix"))
    ));
}

#[test]
fn written_files_are_read_back_unchanged() {
    let mut backend = loaded();
    backend
        .features_mut()
        .remote
        .add(RemoteShare::new("/media/new", "New", "//192.0.2.50/data"))
        .unwrap();
    let c = backend.contribution().unwrap();
    let (client, settings) = (written(&c, "samba.nix"), written(&c, "settings.json"));
    let server = written(&c, "samba-server.nix");
    let again = loaded_with(|s| {
        set(&mut s.client, Some(&client));
        set(&mut s.settings, Some(&settings));
        set(&mut s.server, Some(&server));
    });
    assert_eq!(again.availability(), Availability::Available);
    assert!(
        !again.has_pending_changes(),
        "{:?}",
        again.pending_summary()
    );
    assert_eq!(again.features().remote.items().len(), 4);
}

#[test]
fn a_hand_edited_client_file_is_taken_over_keeping_labels() {
    let backend = loaded_with(|s| {
        let text = s
            .client
            .text()
            .unwrap()
            .replace("//192.0.2.12/public", "//192.0.2.99/public");
        set(&mut s.client, Some(&text));
    });
    assert!(backend.has_pending_changes());
    let public = backend
        .features()
        .remote
        .items()
        .iter()
        .find(|r| r.mount_path == "/media/public")
        .unwrap();
    assert_eq!(public.address, "//192.0.2.99/public");
    assert_eq!(public.label, "Public");
    assert!(backend
        .health()
        .iter()
        .any(|i| i.message.contains("taken over")));
}

#[test]
fn an_incomprehensible_nix_file_degrades_and_is_never_emptied() {
    for text in ["{ a = ; }", "{ lib, ... }: { fileSystems.\"/x\" = lib.mkIf true { device = \"//a/b\"; fsType = \"cifs\"; }; }"] {
        let backend = loaded_with(|s| {
            let json = s.settings.text().unwrap();
            let edited = text.to_owned();
            set(&mut s.client, Some(&edited));
            set(&mut s.settings, Some(&json));
        });
        assert!(matches!(backend.availability(), Availability::Degraded(_)), "{text}");
        assert!(matches!(backend.contribution(), Err(PanelError::Degraded(_))));
        // BUG-QA-01-005 : les problèmes (Degraded ou health()) sont affichés
        // une seule fois, par la fenêtre ; le panneau n'en ajoute pas.
        let Availability::Degraded(issues) = backend.availability() else { unreachable!() };
        assert_eq!(backend.health(), issues, "{text}");
        assert!(backend.features().remote.items().is_empty());
    }
}

#[test]
fn future_or_broken_settings_degrade() {
    for json in [
        "{",
        r#"{"panel":"network-shares","data_version":99,"generated":{},"settings":{}}"#,
    ] {
        let backend = loaded_with(|s| set(&mut s.settings, Some(json)));
        assert!(
            matches!(backend.availability(), Availability::Degraded(_)),
            "{json}"
        );
    }
}

const LEGACY_CLIENT_NIX: &str = "{\n  lib,\n  config,\n  pkgs,\n  ...\n}:\n{\n  fileSystems.\"/media/nas\" = {\n    device = \"//nas.example/data\";\n    fsType = \"cifs\";\n    options = [\n      \"credentials=/etc/nixos/smb-credentials\"\n      \"uid=1000\"\n      \"_netdev\"\n      \"file_mode=0775\"\n      \"dir_mode=0775\"\n      \"nofail\"\n      \"x-gvfs-hide\"\n    ];\n  };\n}\n";
const LEGACY_SETUP_NIX: &str = "{ pkgs, lib, ... }:\n{\n  environment.systemPackages = [ pkgs.cifs-utils ];\n  security.wrappers.\"mount.cifs\" = {\n    setuid = true;\n    owner = \"root\";\n    group = \"root\";\n    source = \"${lib.getBin pkgs.cifs-utils}/bin/mount.cifs\";\n  };\n}\n";
const DEFAULT_NIX_TEXT: &str = "{ ... }:\n{\n  imports = [\n    ./samba.nix\n    ./samba_setup.nix\n    ./samba-server.nix\n    ./other.nix\n  ];\n}\n";

fn legacy_system() -> Backend {
    loaded_with(|s| {
        let paths = SystemPaths::under_root("/nonexistent");
        set(&mut s.settings, None);
        set(&mut s.client, None);
        set(&mut s.server, None);
        s.legacy_client = files::absent(&paths, files::path(shared::LEGACY_CLIENT).unwrap());
        set(&mut s.legacy_client, Some(LEGACY_CLIENT_NIX));
        s.legacy_setup = files::absent(&paths, files::path(shared::LEGACY_SETUP).unwrap());
        set(&mut s.legacy_setup, Some(LEGACY_SETUP_NIX));
        s.legacy_server = files::absent(&paths, files::path(shared::LEGACY_SERVER).unwrap());
        set(
            &mut s.legacy_server,
            Some("{ pkgs, lib, ... }:\n{\n  services.samba.enable = true;\n}\n"),
        );
        let mut default = files::absent(&paths, files::path(shared::DEFAULT_NIX).unwrap());
        set(&mut default, Some(DEFAULT_NIX_TEXT));
        s.default_nix = Some(default);
        s.legacy_bookmarks = vec!["file:///media/nas Mon NAS".into()];
    })
}

#[test]
fn version_0_migration_reads_the_old_files() {
    let backend = legacy_system();
    assert_eq!(backend.availability(), Availability::Available);
    let items = backend.features().remote.items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, "Mon NAS");
    assert_eq!(items[0].uid, Some(1000));
    // Les options imposées ne sont pas dupliquées.
    let c = backend.contribution().unwrap();
    let client = written(&c, "samba.nix");
    assert_eq!(client.matches("\"nofail\"").count(), 1);
    let migrations = backend.migrations();
    assert_eq!(migrations.len(), 1);
    let ops = migrations[0].operations(&[]).unwrap();
    assert_eq!(
        ops.iter()
            .filter(|o| matches!(o, FileOp::RemoveImport { .. }))
            .count(),
        3
    );
    assert_eq!(
        ops.iter()
            .filter(|o| matches!(o, FileOp::Delete { .. }))
            .count(),
        3
    );
    assert!(migrations[0].operations(&["x".into()]).is_err());
    // Le chemin sous /etc/nixos est signalé.
    assert!(backend
        .health()
        .iter()
        .any(|i| i.message.contains("Nix store")));
}

#[test]
fn migration_is_not_offered_once_done() {
    assert!(loaded().migrations().is_empty());
}

#[test]
fn a_legacy_file_with_unknown_content_blocks_the_migration() {
    let backend = loaded_with(|s| {
        let paths = SystemPaths::under_root("/nonexistent");
        set(&mut s.settings, None);
        set(&mut s.client, None);
        set(&mut s.server, None);
        s.legacy_client = files::absent(&paths, files::path(shared::LEGACY_CLIENT).unwrap());
        set(&mut s.legacy_client, Some("{ lib, ... }: { fileSystems.\"/x\" = lib.mkIf true { device = \"//a/b\"; fsType = \"cifs\"; }; }"));
    });
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
}

#[test]
fn bookmarks_are_done_after_a_successful_apply_only() {
    use glfos_core::contract::{Desktop, DesktopEnv, PortError};
    use std::sync::Mutex;
    #[derive(Default)]
    struct Recorder(Mutex<Vec<String>>);
    impl DesktopEnv for Recorder {
        fn desktop(&self) -> Desktop {
            Desktop::Gnome
        }
        fn add_bookmark(&self, uri: &str, label: &str) -> Result<(), PortError> {
            self.0.lock().unwrap().push(format!("add {uri} {label}"));
            Ok(())
        }
        fn remove_bookmark(&self, uri: &str) -> Result<(), PortError> {
            self.0.lock().unwrap().push(format!("remove {uri}"));
            Ok(())
        }
        fn add_desktop_shortcut(&self, name: &str, _: &str) -> Result<(), PortError> {
            self.0.lock().unwrap().push(format!("shortcut {name}"));
            Ok(())
        }
        fn remove_desktop_shortcut(&self, name: &str) -> Result<(), PortError> {
            self.0.lock().unwrap().push(format!("unshortcut {name}"));
            Ok(())
        }
    }
    let recorder = Arc::new(Recorder::default());
    let mut p = ports(RunMode::Demo);
    p.desktop = recorder.clone();
    let mut backend = backend(&p);
    let data = backend.load_job()().unwrap();
    backend.on_loaded(data).unwrap();
    let mut share = RemoteShare::new("/media/new", "New", "//192.0.2.50/data");
    share.show_on_desktop = true;
    backend.features_mut().remote.add(share).unwrap();
    let c = backend.contribution().unwrap();
    // Rechargement avant application : rien n'est fait.
    backend.load_job()().unwrap();
    assert!(recorder.0.lock().unwrap().is_empty());
    // Le disque contient maintenant ce qui a été soumis (démo : on simule).
    let json = written(&c, "settings.json");
    let sent = backend.submitted.borrow().clone().unwrap();
    assert_eq!(sent.settings_json, json);
    let mut snapshot = files::demo_snapshot(&SystemPaths::under_root("/nonexistent")).unwrap();
    set(&mut snapshot.settings, Some(&json));
    let ops = bookmarks::domain::plan(&sent.before, &sent.after);
    assert!(bookmarks::infrastructure::apply(recorder.as_ref(), &ops).is_empty());
    let log = recorder.0.lock().unwrap().clone();
    assert!(log.iter().any(|l| l == "add file:///media/new New"));
    assert!(log.iter().any(|l| l == "shortcut New"));
}

#[test]
fn load_failure_degrades_and_never_empties() {
    let mut backend = loaded();
    backend.on_load_failed(PanelError::Read {
        path: "/etc/nixos/x".into(),
        message: "permission denied".into(),
    });
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(backend.features().remote.items().is_empty());
    assert!(matches!(
        backend.contribution(),
        Err(PanelError::Degraded(_))
    ));
}

#[test]
fn missing_prerequisites_are_added() {
    let backend = loaded_with(|s| {
        let json = s.settings.text().unwrap();
        // Un samba.nix reconnu mais sans prérequis (écrit à la main puis relu) :
        // l'empreinte ne correspond plus, le fichier est repris puis régénéré.
        set(&mut s.client, Some("{ ... }: { }\n"));
        set(&mut s.settings, Some(&json));
    });
    assert!(backend.has_pending_changes());
    assert!(!backend.features().requirements.missing().is_empty());
}
