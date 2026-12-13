//! Tests internes du panneau de démonstration : contrat de §4.3 à §4.5 vérifié
//! de façon triviale (la suite de contrat générique est celle de
//! `glfos-panel-testkit`, TEST-01).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use glfos_core::contract::{FileInfo, FileSystem, PortError};
use glfos_core::SystemPaths;
use glfos_panel_api::secrecy::SecretString;

use super::*;

const ROOT: &str = "/sandbox";

#[derive(Default)]
struct MemFs {
    files: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
    broken: BTreeSet<PathBuf>,
}

impl MemFs {
    fn with(files: &[(&str, &str)]) -> Self {
        let paths = SystemPaths::under_root(ROOT);
        let map = files
            .iter()
            .map(|(rel, content)| (paths.etc_nixos.join(rel), content.as_bytes().to_vec()))
            .collect();
        MemFs {
            files: Mutex::new(map),
            broken: BTreeSet::new(),
        }
    }
}

impl FileSystem for MemFs {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, PortError> {
        if self.broken.contains(path) {
            return Err(PortError::Io {
                path: path.to_path_buf(),
                message: "permission denied".into(),
            });
        }
        Ok(self.files.lock().unwrap().get(path).cloned())
    }
    fn metadata(&self, _: &Path) -> Result<Option<FileInfo>, PortError> {
        Err(PortError::NotImplemented("metadata"))
    }
    fn list_dir(&self, _: &Path) -> Result<Vec<String>, PortError> {
        Err(PortError::NotImplemented("list_dir"))
    }
    fn write_atomic(&self, path: &Path, contents: &[u8], _: u32) -> Result<(), PortError> {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), contents.to_vec());
        Ok(())
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.files.lock().unwrap().remove(path);
        Ok(())
    }
    fn create_dir_all(&self, _: &Path, _: u32) -> Result<(), PortError> {
        Ok(())
    }
}

fn ports(fs: MemFs) -> Ports {
    let mut ports = Ports::unimplemented(SystemPaths::under_root(ROOT));
    ports.fs = Arc::new(fs);
    ports
}

fn loaded(fs: MemFs) -> DemoBackend {
    let mut backend = backend(&ports(fs));
    match (backend.load_job())() {
        Ok(data) => backend.on_loaded(data).unwrap(),
        Err(e) => backend.on_load_failed(e),
    }
    backend
}

/// Fichiers tels que les écrirait une application de `settings`.
fn applied(settings: &DemoSettings) -> Vec<(String, String)> {
    let nix = generate_nix(settings);
    let json = encode_settings(settings, &nix);
    vec![
        ("customConfig/GLF-Apps/demo/demo.nix".into(), nix),
        ("customConfig/GLF-Apps/demo/settings.json".into(), json),
    ]
}

fn fs_of(files: &[(String, String)]) -> MemFs {
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    MemFs::with(&refs)
}

fn hello() -> DemoSettings {
    DemoSettings {
        enabled: true,
        message: "Hello".into(),
    }
}

/// Applique une contribution sur un système de fichiers en mémoire (écritures seules).
fn apply(files: &mut Vec<(String, String)>, contribution: &Contribution) {
    for op in &contribution.files {
        if let FileOp::Write { path, content, .. } = op {
            files.retain(|(p, _)| p != path.as_str());
            files.push((path.to_string(), content.clone()));
        }
    }
}

#[test]
fn registry_conventions() {
    assert!(descriptor().check().is_ok());
    assert_eq!(privileged_handler().map(|h| h.panel_id()), Some("demo"));
}

#[test]
fn fresh_system_has_nothing_pending() {
    let backend = loaded(MemFs::default());
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    assert!(backend.contribution().unwrap().is_empty());
    assert_eq!(backend.settings(), Some(&DemoSettings::default()));
}

#[test]
fn case_identical_fingerprint() {
    let backend = loaded(fs_of(&applied(&hello())));
    assert_eq!(backend.settings(), Some(&hello()));
    assert!(!backend.has_pending_changes());
    assert!(backend.health().is_empty());
}

#[test]
fn case_modified_and_recognized() {
    let mut files = applied(&hello());
    files[0].1 = files[0].1.replace("\"Hello\"", "\"Edited by hand\"");
    let backend = loaded(fs_of(&files));
    assert_eq!(
        backend.settings().map(|s| s.message.as_str()),
        Some("Edited by hand")
    );
    assert!(backend.has_pending_changes());
    assert_eq!(backend.health()[0].severity, Severity::Info);
    // La prochaine application régénère la forme canonique.
    let contribution = backend.contribution().unwrap();
    let FileOp::Write { content, .. } = &contribution.files[0] else {
        panic!("expected a write");
    };
    assert_eq!(
        *content,
        generate_nix(&DemoSettings {
            enabled: true,
            message: "Edited by hand".into()
        })
    );
}

#[test]
fn case_modified_and_unknown_is_degraded() {
    let mut files = applied(&hello());
    files[0].1 = "{ ... }:\n{\n  services.openssh.enable = true;\n}\n".into();
    let backend = loaded(fs_of(&files));
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(matches!(
        backend.contribution(),
        Err(PanelError::Degraded(_))
    ));
    assert!(backend.settings().is_none());
}

#[test]
fn case_json_missing() {
    let files = applied(&hello());
    let backend = loaded(fs_of(&files[..1]));
    assert_eq!(backend.settings(), Some(&hello()));
    assert!(backend.has_pending_changes());
}

#[test]
fn case_nix_missing() {
    let files = applied(&hello());
    let backend = loaded(fs_of(&files[1..]));
    assert_eq!(backend.settings(), Some(&hello()));
    assert!(backend.has_pending_changes());
    assert_eq!(backend.contribution().unwrap().files.len(), 2);
}

#[test]
fn case_future_version_is_degraded_and_never_written() {
    let mut files = applied(&hello());
    files[1].1 = files[1]
        .1
        .replace("\"data_version\": 1", "\"data_version\": 2");
    let backend = loaded(fs_of(&files));
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(backend.contribution().is_err());
    assert!(!backend.has_pending_changes());
}

#[test]
fn read_error_is_degraded_never_empty() {
    let paths = SystemPaths::under_root(ROOT);
    let mut fs = fs_of(&applied(&hello()));
    fs.broken.insert(
        paths
            .etc_nixos
            .join("customConfig/GLF-Apps/demo/settings.json"),
    );
    let backend = loaded(fs);
    let Availability::Degraded(issues) = backend.availability() else {
        panic!("expected Degraded");
    };
    assert!(issues[0].path.is_some());
    assert!(backend.settings().is_none());
    assert!(backend.contribution().is_err());
}

#[test]
fn not_loaded_refuses_contribution() {
    let backend = backend(&ports(MemFs::default()));
    assert_eq!(backend.contribution().unwrap_err(), PanelError::NotLoaded);
}

#[test]
fn contribution_targets_managed_files_and_round_trips() {
    let mut backend = loaded(MemFs::default());
    backend.set_enabled(true);
    backend.set_message("Bonjour ${pkgs} \"x\"");
    assert!(backend.has_pending_changes());
    let contribution = backend.contribution().unwrap();
    assert_eq!(contribution.rebuild, RebuildMode::Switch);
    let written: BTreeSet<String> = contribution
        .files
        .iter()
        .map(|f| f.path().to_string())
        .collect();
    let managed: BTreeSet<String> = DESCRIPTOR
        .managed_paths()
        .unwrap()
        .into_iter()
        .map(|p| p.to_string())
        .collect();
    assert_eq!(written, managed);
    assert!(contribution
        .files
        .iter()
        .all(|f| *f.expected() == glfos_panel_api::ExpectedFile::Absent));

    // Génération → lecture → mêmes données, et plus rien en attente.
    let mut files = Vec::new();
    apply(&mut files, &contribution);
    let reloaded = loaded(fs_of(&files));
    assert_eq!(reloaded.settings(), backend.settings());
    assert!(!reloaded.has_pending_changes());
}

#[test]
fn output_is_deterministic() {
    let mut a = loaded(MemFs::default());
    let mut b = loaded(MemFs::default());
    for backend in [&mut a, &mut b] {
        backend.set_enabled(true);
        backend.set_message("Same");
    }
    assert_eq!(a.contribution().unwrap(), b.contribution().unwrap());
}

#[test]
fn discard_restores_loaded_state() {
    let mut backend = loaded(fs_of(&applied(&hello())));
    backend.set_message("Changed");
    backend.set_marker(Some("mark".into()));
    backend.set_pin(Some(SecretString::from("1234".to_owned())));
    assert!(backend.has_pending_changes());
    backend.discard();
    assert!(!backend.has_pending_changes());
    assert_eq!(backend.settings(), Some(&hello()));
    assert!(backend.pending_summary().is_empty());
}

#[test]
fn validation_blocks_contribution() {
    let mut backend = loaded(MemFs::default());
    backend.set_enabled(true);
    backend.set_message("");
    assert!(backend.validate().is_err());
    assert!(matches!(
        backend.contribution(),
        Err(PanelError::Invalid(_))
    ));
}

#[test]
fn actions_and_secrets() {
    let mut backend = loaded(fs_of(&applied(&hello())));
    backend.set_marker(Some("mark".into()));
    backend.set_pin(Some(SecretString::from("1234".to_owned())));
    let contribution = backend.contribution().unwrap();
    assert!(contribution.files.is_empty());
    assert_eq!(contribution.rebuild, RebuildMode::None);
    assert_eq!(contribution.actions.len(), 2);
    assert_eq!(contribution.secrets.len(), 1);
    // Chaque action est acceptée par le handler du panneau.
    let store: glfos_panel_api::SecretStore = contribution.secrets.iter().cloned().collect();
    for action in &contribution.actions {
        assert!(DemoHandler.parse(action, &store).is_ok());
    }
    // Aucun secret dans Debug ni dans la contribution sérialisée.
    let debug = format!("{backend:?}{contribution:?}");
    let actions = serde_json::to_string(&contribution.actions).unwrap();
    assert!(!debug.contains("1234") && !actions.contains("1234"));
}

#[test]
fn immediate_request_is_valid() {
    let backend = loaded(MemFs::default());
    let request = backend.immediate_marker_request("Now").unwrap();
    assert!(request
        .check(&glfos_core::entity::PlanLimits::DEFAULT)
        .is_ok());
    assert!(backend.immediate_marker_request("").is_err());
}

#[test]
fn legacy_migration_is_detected_and_idempotent() {
    let legacy = generate_nix(&hello());
    let default_nix = "{ ... }:\n{\n  imports = [ ./demo.nix ];\n}\n";
    let backend = loaded(MemFs::with(&[
        ("customConfig/demo.nix", legacy.as_str()),
        ("customConfig/default.nix", default_nix),
    ]));
    assert_eq!(backend.settings(), Some(&hello()));
    let migrations = backend.migrations();
    assert_eq!(migrations.len(), 1);
    let ops = migrations[0].operations(&[]).unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].kind(), "remove_import");
    assert_eq!(ops[1].kind(), "delete");
    assert_eq!(migrations[0].operations(&[]).unwrap(), ops);

    // Système migré : plus aucune migration.
    let migrated = loaded(fs_of(&applied(&hello())));
    assert!(migrated.migrations().is_empty());
}

#[test]
fn demo_mode_does_not_touch_the_system() {
    let mut ports = Ports::unimplemented(SystemPaths::system());
    ports.mode = RunMode::Demo;
    let mut backend = backend(&ports);
    let data = (backend.load_job())().unwrap();
    backend.on_loaded(data).unwrap();
    assert_eq!(backend.availability(), Availability::Available);
}

#[test]
fn unexpected_loaded_type() {
    let mut backend = backend(&ports(MemFs::default()));
    assert_eq!(
        backend.on_loaded(Loaded::new(1_u8)).unwrap_err(),
        PanelError::UnexpectedLoaded
    );
}

/// `PanelBackend::rebase` par défaut (§5.9) : recharge sans modification en
/// attente, sinon renvoie `false` sans toucher à l'état.
#[test]
fn default_rebase_reloads_only_without_pending_changes() {
    let mut backend = loaded(fs_of(&applied(&hello())));
    let data = (backend.load_job())().unwrap();
    assert!(backend.rebase(data).unwrap());

    backend.set_message("Changed");
    let data = (backend.load_job())().unwrap();
    assert!(!backend.rebase(data).unwrap());
    assert!(backend.has_pending_changes());
    assert_eq!(
        backend.settings().map(|s| s.message.as_str()),
        Some("Changed")
    );
}
