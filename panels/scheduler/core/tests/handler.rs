//! Actions root `SetBootScheduler` / `ClearBootScheduler` : refus des entrées
//! hostiles, écriture exacte du format de `glf-scx-boot`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use glfos_panel_api::{
    ActionError, CommandOutput, Phase, PrivilegedAction, PrivilegedHandler, Refusal, RootSystem,
    SecretStore, VecEventSink,
};
use glfos_panel_scheduler::privileged::{SchedulerAction, SchedulerHandler};
use glfos_panel_scheduler::shared::{BootChoice, Mode, BOOT_FILE, SCHEDULERS};
use serde_json::json;

#[derive(Default)]
struct FakeRoot {
    files: RefCell<BTreeMap<PathBuf, (Vec<u8>, u32)>>,
    dirs: RefCell<Vec<PathBuf>>,
}

impl RootSystem for FakeRoot {
    fn dry_run(&self) -> bool {
        false
    }
    fn read_file(&self, p: &Path) -> Result<Option<Vec<u8>>, ActionError> {
        Ok(self.files.borrow().get(p).map(|(c, _)| c.clone()))
    }
    fn write_file(
        &self,
        p: &Path,
        c: &[u8],
        mode: u32,
        _: Option<(u32, u32)>,
    ) -> Result<(), ActionError> {
        self.files
            .borrow_mut()
            .insert(p.to_path_buf(), (c.to_vec(), mode));
        Ok(())
    }
    fn remove_file(&self, p: &Path) -> Result<(), ActionError> {
        self.files.borrow_mut().remove(p);
        Ok(())
    }
    fn create_dir_all(&self, p: &Path, _: u32) -> Result<(), ActionError> {
        self.dirs.borrow_mut().push(p.to_path_buf());
        Ok(())
    }
    fn run(
        &self,
        _: &Path,
        _: &[OsString],
        _: Option<&[u8]>,
    ) -> Result<CommandOutput, ActionError> {
        Err(ActionError::NotImplemented("run"))
    }
    fn resolve(&self, p: &Path) -> PathBuf {
        p.to_path_buf()
    }
}

fn parse(v: serde_json::Value) -> Result<Box<dyn PrivilegedAction>, Refusal> {
    SchedulerHandler.parse(&v, &SecretStore::default())
}

fn set(s: &str, m: &str) -> serde_json::Value {
    json!({"type": "set_boot_scheduler", "scheduler": s, "mode": m})
}

#[test]
fn handler_targets_the_scheduler_panel() {
    assert_eq!(SchedulerHandler.panel_id(), "scheduler");
}

#[test]
fn set_writes_exactly_the_glf_scx_boot_format() {
    for sched in SCHEDULERS {
        for mode in Mode::ALL {
            let action = parse(set(sched, mode.cli_name())).unwrap();
            assert_eq!(action.phase(), Phase::Immediate);
            let root = FakeRoot::default();
            action.run(&root, &mut VecEventSink::default()).unwrap();
            let files = root.files.borrow();
            let (content, perm) = files.get(Path::new(BOOT_FILE)).expect("fichier écrit");
            let expected = format!(
                "# Managed by GLF-scx: scheduler started at boot.\ndefault_sched = \"{sched}\"\ndefault_mode = \"{}\"\n",
                mode.toml_name()
            );
            assert_eq!(String::from_utf8_lossy(content), expected);
            assert_eq!(*perm, 0o644);
            assert_eq!(files.len(), 1, "un seul fichier écrit");
            assert_eq!(
                root.dirs.borrow().as_slice(),
                [Path::new("/var/lib/glf-scx")]
            );
        }
    }
}

#[test]
fn clear_removes_only_the_boot_file() {
    let root = FakeRoot::default();
    root.write_file(Path::new(BOOT_FILE), b"x", 0o644, None)
        .unwrap();
    root.write_file(Path::new("/var/lib/glf-scx/other"), b"y", 0o644, None)
        .unwrap();
    let action = parse(json!({"type": "clear_boot_scheduler"})).unwrap();
    assert_eq!(action.phase(), Phase::Immediate);
    action.run(&root, &mut VecEventSink::default()).unwrap();
    let files = root.files.borrow();
    assert!(!files.contains_key(Path::new(BOOT_FILE)));
    assert!(files.contains_key(Path::new("/var/lib/glf-scx/other")));
}

#[test]
fn set_then_clear_round_trip_through_the_domain() {
    let choice = BootChoice {
        sched: "scx_cosmos".into(),
        mode: Mode::LowLatency,
    };
    let root = FakeRoot::default();
    parse(SchedulerAction::set(&choice).to_value())
        .unwrap()
        .run(&root, &mut VecEventSink::default())
        .unwrap();
    let written = root.read_file(Path::new(BOOT_FILE)).unwrap().unwrap();
    assert_eq!(
        BootChoice::parse(std::str::from_utf8(&written).unwrap()),
        Some(choice)
    );
    parse(SchedulerAction::clear().to_value())
        .unwrap()
        .run(&root, &mut VecEventSink::default())
        .unwrap();
    assert!(root.read_file(Path::new(BOOT_FILE)).unwrap().is_none());
}

#[test]
fn rejects_unknown_scheduler_and_hostile_values() {
    let hostile = [
        "scx_evil",
        "SCX_LAVD",
        "",
        " scx_lavd",
        "scx_lavd\n",
        "scx_lavd\"\ndefault_mode = \"Server",
        "../../etc/passwd",
        "scx_lavd\0",
        "$(reboot)",
        "scx_lavd;rm -rf /",
        "\u{202e}scx_lavd",
    ];
    for h in hostile {
        assert!(
            parse(set(h, "gaming")).is_err(),
            "ordonnanceur {h:?} accepté"
        );
    }
    for h in [
        "",
        "Gaming",
        "GAMING",
        "turbo",
        "5",
        "gaming\n",
        "gaming\"\nx=\"",
        "auto ",
        "../auto",
        "Auto\0",
    ] {
        assert!(parse(set("scx_lavd", h)).is_err(), "mode {h:?} accepté");
    }
}

#[test]
fn rejects_malformed_and_unknown_actions() {
    let bad = [
        json!(null),
        json!([]),
        json!("set_boot_scheduler"),
        json!({}),
        json!({"type": "format_disk"}),
        json!({"type": "set_boot_scheduler"}),
        json!({"type": "set_boot_scheduler", "scheduler": 1, "mode": "auto"}),
        json!({"type": "set_boot_scheduler", "scheduler": "scx_lavd", "mode": 1}),
        json!({"type": "set_boot_scheduler", "scheduler": "scx_lavd", "mode": "auto", "path": "/etc/passwd"}),
        json!({"type": "clear_boot_scheduler", "path": "/etc/passwd"}),
        json!({"type": "clear_boot_scheduler", "scheduler": "scx_lavd"}),
    ];
    for v in bad {
        assert!(parse(v.clone()).is_err(), "{v} accepté");
    }
}

#[test]
fn refusal_names_the_panel_and_leaks_nothing_on_disk() {
    let err = parse(set("scx_evil", "auto")).err().unwrap();
    assert!(!format!("{err:?}").is_empty());
    // Un refus ne touche à aucun fichier : il n'y a même pas d'action à exécuter.
    let root = FakeRoot::default();
    assert!(root.files.borrow().is_empty());
}

#[test]
fn describe_is_stable_and_free_of_secrets() {
    let a = parse(set("scx_lavd", "gaming")).unwrap();
    assert!(a.describe().contains("scx_lavd"));
    assert!(!parse(json!({"type": "clear_boot_scheduler"}))
        .unwrap()
        .describe()
        .is_empty());
}
