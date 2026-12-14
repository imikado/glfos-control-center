//! Formatage (§5.6, §6.2) : le panneau qui peut détruire des données.
//! Aucun périphérique réel : le handler lance les faux `lsblk`, `sgdisk` et `mkfs.ext4`
//! de `tests/fixtures/bin/`, copiés dans un bac à sable (`<racine>/run/current-system/sw/bin/`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::*;
use glfos_panel_api::{
    ActionError, CommandOutput, Phase, PrivilegedHandler, RootSystem, SecretStore, VecEventSink,
};
use glfos_panel_disks::privileged::{DisksAction, DisksHandler};
use glfos_panel_disks::shared::Programs;
use serde_json::{json, Value};

/// Système root simulé : programmes lancés pour de vrai, mais ce sont les faux du dépôt.
struct SandboxRoot {
    dir: PathBuf,
    dry: bool,
}

impl RootSystem for SandboxRoot {
    fn dry_run(&self) -> bool {
        self.dry
    }
    fn read_file(&self, _: &Path) -> Result<Option<Vec<u8>>, ActionError> {
        Err(ActionError::NotImplemented("read_file"))
    }
    fn write_file(
        &self,
        _: &Path,
        _: &[u8],
        _: u32,
        _: Option<(u32, u32)>,
    ) -> Result<(), ActionError> {
        panic!("le formatage n'écrit aucun fichier")
    }
    fn remove_file(&self, _: &Path) -> Result<(), ActionError> {
        panic!("le formatage ne supprime aucun fichier")
    }
    fn create_dir_all(&self, _: &Path, _: u32) -> Result<(), ActionError> {
        panic!("le formatage ne crée aucun dossier")
    }
    fn run(
        &self,
        program: &Path,
        args: &[OsString],
        _: Option<&[u8]>,
    ) -> Result<CommandOutput, ActionError> {
        // Garde-fou du test : seuls les faux du bac à sable peuvent être lancés.
        assert!(
            program.starts_with(&self.dir),
            "programme hors du bac à sable : {program:?}"
        );
        if self.dry {
            return Ok(CommandOutput {
                status: Some(0),
                ..CommandOutput::default()
            });
        }
        let out = Command::new(program)
            .args(args)
            .env_clear()
            .env("GLFOS_CC_ROOT", &self.dir)
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .output()
            .unwrap();
        Ok(CommandOutput {
            status: out.status.code(),
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }
    fn resolve(&self, p: &Path) -> PathBuf {
        self.dir.join(p.strip_prefix("/").unwrap_or(p))
    }
}

struct Lab {
    sb: glfos_panel_testkit::Sandbox,
}

impl Lab {
    fn new(lsblk_json: &str) -> Lab {
        let sb = glfos_panel_testkit::Sandbox::new().unwrap();
        let dir = sb.root();
        let bin = dir.join("run/current-system/sw/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fx = manifest().join("../../../tests/fixtures/bin");
        for p in ["lsblk", "sgdisk", "mkfs.ext4"] {
            std::fs::copy(fx.join(p), bin.join(p)).unwrap();
        }
        std::fs::write(dir.join("lsblk.json"), lsblk_json).unwrap();
        std::fs::write(
            bin.join("fake-lsblk.env"),
            format!("FAKE_LSBLK_OUTPUT={}\n", dir.join("lsblk.json").display()),
        )
        .unwrap();
        Lab { sb }
    }
    fn standard() -> Lab {
        Lab::new(&fixture("lsblk-format-sandbox.json"))
    }
    fn root(&self, dry: bool) -> SandboxRoot {
        SandboxRoot {
            dir: self.sb.root().to_owned(),
            dry,
        }
    }
    fn handler(&self) -> DisksHandler {
        DisksHandler::with_programs(Programs::in_dir("/run/current-system/sw/bin"))
    }
    fn set_env(&self, prog: &str, line: &str) {
        std::fs::write(
            self.sb
                .root()
                .join(format!("run/current-system/sw/bin/fake-{prog}.env")),
            format!("{line}\n"),
        )
        .unwrap();
    }
    fn calls(&self, prog: &str) -> Vec<String> {
        std::fs::read_to_string(self.sb.root().join(format!("fake-{prog}.calls")))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
    /// Revérification + sgdisk + mkfs : `Ok` ou la raison du refus.
    fn format(&self, action: Value, dry: bool) -> Result<Vec<String>, String> {
        let parsed = self
            .handler()
            .parse(&action, &SecretStore::default())
            .map_err(|r| format!("parse: {r:?}"))?;
        let mut log = VecEventSink::default();
        parsed
            .run(&self.root(dry), &mut log)
            .map_err(|e| format!("{e}"))?;
        Ok(vec![])
    }
    fn nothing_destructive_ran(&self) {
        assert_eq!(self.calls("sgdisk"), Vec::<String>::new(), "sgdisk lancé");
        assert_eq!(self.calls("mkfs.ext4"), Vec::<String>::new(), "mkfs lancé");
    }
}

/// Action telle que l'interface la construit pour le disque `sdX` de la fixture.
fn action(device: &str, size: u64, model: &str, serial: &str) -> Value {
    json!({"type":"format_disk","device":device,"label":"Data","owner_uid":1000,"owner_gid":100,
           "size":size,"model":model,"serial":serial})
}

fn free_disk() -> Value {
    action("/dev/sde", 5000, "FREE-ANON", "E")
}

#[test]
fn the_action_is_immediate_and_describes_the_disk() {
    let lab = Lab::standard();
    let a = lab
        .handler()
        .parse(&free_disk(), &SecretStore::default())
        .unwrap();
    assert_eq!(a.phase(), Phase::Immediate);
    let d = a.describe();
    assert!(
        d.contains("/dev/sde") && d.contains("5000") && d.contains("FREE-ANON"),
        "{d}"
    );
    assert_eq!(lab.handler().panel_id(), "disks");
}

#[test]
fn happy_path_runs_exactly_the_expected_commands_on_fakes() {
    let lab = Lab::standard();
    lab.format(free_disk(), false).unwrap();
    assert_eq!(
        lab.calls("sgdisk"),
        [
            "--zap-all /dev/sde",
            "--clear --new=1:0:0 --typecode=1:8300 /dev/sde"
        ]
    );
    assert_eq!(
        lab.calls("mkfs.ext4"),
        ["-q -F -L Data -E root_owner=1000:100 /dev/sde1"]
    );
    // lsblk relu en root avant d'agir (au moins une fois).
    assert!(!lab.calls("lsblk").is_empty());
}

#[test]
fn nvme_partition_naming_and_empty_label() {
    let lab = Lab::standard();
    let mut a = action("/dev/nvme0n1", 7000, "NVME-ANON", "G");
    a["label"] = json!("");
    lab.format(a, false).unwrap();
    assert_eq!(
        lab.calls("mkfs.ext4"),
        ["-q -F -E root_owner=1000:100 /dev/nvme0n1p1"]
    );
}

#[test]
fn dry_run_executes_nothing() {
    let lab = Lab::standard();
    // Même un disque monté ne lance rien en dry-run : rien n'est exécuté du tout.
    lab.format(action("/dev/sdb", 2000, "MNT-ANON", "B"), true)
        .unwrap();
    lab.format(free_disk(), true).unwrap();
    lab.nothing_destructive_ran();
    assert!(lab.calls("lsblk").is_empty());
}

// --- refus à l'analyse de l'action (aucun programme lancé) ---

#[test]
fn hostile_or_wrong_device_names_are_refused_at_parse() {
    let lab = Lab::standard();
    for dev in [
        "../dev/sde",
        "/dev/sde ",
        "/dev/s de",
        "/dev/sde\n",
        "/dev/../dev/sde",
        "/dev/sde/../sdf",
        "sde",
        "",
        "/dev/sde;rm -rf /",
        "/dev/sde\0",
        "/etc/passwd",
        "/dev/null",
        "/dev/zero",
        "/dev/loop0",
        "/dev/sr0",
        "/dev/dm-0",
        "/dev/mapper/luks-h",
        "/dev/disk/by-id/x",
        "/tmp/disk",
        "//dev/sde",
        "/dev//sde",
        "/dev/sde1",
        "/dev/nvme0n1p1",
        "/dev/mmcblk0p1",
        "/dev/SDE",
        "-rf",
        "/dev/sde$(id)",
        "/dev/sde`id`",
    ] {
        let r = lab.format(action(dev, 5000, "FREE-ANON", "E"), false);
        assert!(r.is_err(), "{dev:?} accepté");
    }
    lab.nothing_destructive_ran();
}

#[test]
fn malformed_actions_are_refused() {
    let lab = Lab::standard();
    let mut extra = free_disk();
    extra["extra"] = json!(1);
    let mut no_size = free_disk();
    no_size.as_object_mut().unwrap().remove("size");
    for bad in [
        extra,
        no_size,
        json!({"type":"format_all"}),
        json!({"type":"format_disk"}),
        json!("format"),
        json!(null),
        json!([]),
        {
            let mut a = free_disk();
            a["size"] = json!("5000");
            a
        },
        {
            let mut a = free_disk();
            a["owner_uid"] = json!(-1);
            a
        },
    ] {
        assert!(lab.format(bad.clone(), false).is_err(), "{bad}");
    }
    lab.nothing_destructive_ran();
}

#[test]
fn hostile_labels_and_owners_are_refused() {
    let lab = Lab::standard();
    for label in [
        "a/b",
        "a\nb",
        "a\tb",
        "x\0y",
        "0123456789abcdefg",
        "éééééééé!",
    ] {
        let mut a = free_disk();
        a["label"] = json!(label);
        assert!(lab.format(a, false).is_err(), "{label:?}");
    }
    for (uid, gid) in [(60000, 100), (1000, 60000), (u32::MAX, 0)] {
        let mut a = free_disk();
        a["owner_uid"] = json!(uid);
        a["owner_gid"] = json!(gid);
        assert!(lab.format(a, false).is_err(), "{uid}:{gid}");
    }
    // Étiquette de 16 octets exactement : acceptée. Option de ligne de commande déguisée : passée en argument, pas interprétée.
    let mut ok = free_disk();
    ok["label"] = json!("0123456789abcdef");
    lab.format(ok, false).unwrap();
    let mut dash = free_disk();
    dash["label"] = json!("-F");
    lab.format(dash, false).unwrap();
    assert_eq!(
        lab.calls("mkfs.ext4")[1],
        "-q -F -L -F -E root_owner=1000:100 /dev/sde1"
    );
}

// --- refus à la revérification root (aucun sgdisk ni mkfs) ---

fn assert_refused_without_effect(lab: &Lab, a: Value, needle: &str) {
    let r = lab.format(a, false);
    let err = r.expect_err("le formatage devait être refusé");
    assert!(err.to_lowercase().contains(needle), "{err}");
    lab.nothing_destructive_ran();
    assert!(
        !lab.calls("lsblk").is_empty(),
        "lsblk n'a pas été relu en root"
    );
}

#[test]
fn refuses_a_disk_with_mounted_partitions() {
    assert_refused_without_effect(
        &Lab::standard(),
        action("/dev/sdb", 2000, "MNT-ANON", "B"),
        "mounted",
    );
}

#[test]
fn refuses_the_disk_holding_root_boot_nix() {
    assert_refused_without_effect(
        &Lab::standard(),
        action("/dev/sda", 1000, "SYS-ANON", "A"),
        "operating system",
    );
    let nvme = Lab::new(&fixture("lsblk-nvme-btrfs-subvolumes.json"));
    assert_refused_without_effect(
        &nvme,
        action("/dev/nvme0n1", 512110190592, "NVME-ANON", "SERIAL-ANON-1"),
        "operating system",
    );
}

#[test]
fn refuses_swap() {
    assert_refused_without_effect(
        &Lab::standard(),
        action("/dev/sdc", 3000, "SWP-ANON", "C"),
        "swap",
    );
}

#[test]
fn refuses_a_mounted_decrypted_volume_below_a_partition() {
    assert_refused_without_effect(
        &Lab::standard(),
        action("/dev/sdg", 8000, "LUKS-ANON", "H"),
        "mounted",
    );
}

#[test]
fn refuses_a_read_only_disk() {
    assert_refused_without_effect(
        &Lab::standard(),
        action("/dev/sdd", 4000, "RO-ANON", "D"),
        "read-only",
    );
}

#[test]
fn refuses_when_size_model_or_serial_changed_since_display() {
    let lab = Lab::standard();
    for a in [
        action("/dev/sde", 5001, "FREE-ANON", "E"),
        action("/dev/sde", 5000, "OTHER", "E"),
        action("/dev/sde", 5000, "FREE-ANON", "Z"),
        {
            let mut a = free_disk();
            a.as_object_mut().unwrap().remove("serial");
            a["serial"] = Value::Null;
            a
        },
        {
            let mut a = free_disk();
            a["model"] = Value::Null;
            a
        },
    ] {
        assert_refused_without_effect(&lab, a.clone(), "changed");
    }
}

#[test]
fn refuses_a_disk_that_vanished() {
    let lab = Lab::standard();
    assert_refused_without_effect(&lab, action("/dev/sdx", 1, "X", "X"), "not found");
}

#[test]
fn rechecks_as_root_when_the_disk_changed_between_display_and_action() {
    // L'interface a vu sde libre ; entre-temps il a été monté.
    let lab = Lab::standard();
    let before = lab.format(free_disk(), true);
    assert!(before.is_ok());
    let mounted = fixture("lsblk-format-sandbox.json").replacen(
        r#""fstype":"ext4","uuid":"00000000-0000-4000-8000-000000000005","mountpoints":[null]"#,
        r#""fstype":"ext4","uuid":"00000000-0000-4000-8000-000000000005","mountpoints":["/media/new"]"#,
        1,
    );
    assert_ne!(mounted, fixture("lsblk-format-sandbox.json"));
    std::fs::write(lab.sb.root().join("lsblk.json"), mounted).unwrap();
    assert_refused_without_effect(&lab, free_disk(), "mounted");
}

#[test]
fn lsblk_failure_or_garbage_means_no_formatting() {
    let lab = Lab::standard();
    lab.set_env(
        "lsblk",
        &format!(
            "FAKE_LSBLK_OUTPUT={}\nFAKE_LSBLK_CODE=1",
            lab.sb.root().join("lsblk.json").display()
        ),
    );
    assert!(lab.format(free_disk(), false).is_err());
    lab.nothing_destructive_ran();
    let lab = Lab::new("not json");
    assert!(lab.format(free_disk(), false).is_err());
    lab.nothing_destructive_ran();
}

// --- échecs des programmes ---

#[test]
fn sgdisk_failure_stops_before_mkfs() {
    let lab = Lab::standard();
    lab.set_env("sgdisk", "FAKE_SGDISK_CODE=2");
    let err = lab.format(free_disk(), false).unwrap_err();
    assert!(err.contains("sgdisk"), "{err}");
    assert_eq!(lab.calls("sgdisk").len(), 1, "arrêt dès le premier échec");
    assert!(lab.calls("mkfs.ext4").is_empty());
}

#[test]
fn mkfs_failure_is_reported() {
    let lab = Lab::standard();
    lab.set_env("mkfs.ext4", "FAKE_MKFS_EXT4_CODE=1");
    let err = lab.format(free_disk(), false).unwrap_err();
    assert!(err.contains("mkfs.ext4"), "{err}");
}

#[test]
fn a_partition_that_never_appears_is_an_error_without_mkfs() {
    // sdf n'a pas de partition : le faux lsblk n'en montrera jamais.
    let lab = Lab::standard();
    let err = lab
        .format(action("/dev/sdf", 6000, "BARE-ANON", "F"), false)
        .unwrap_err();
    assert!(err.contains("did not appear"), "{err}");
    assert!(lab.calls("mkfs.ext4").is_empty());
}

#[test]
fn only_sandbox_programs_are_ever_run() {
    // Garde-fou : le SandboxRoot panique si un programme hors bac à sable est demandé.
    let lab = Lab::standard();
    let h = DisksHandler::with_programs(Programs::in_dir("/usr/bin"));
    let a = h.parse(&free_disk(), &SecretStore::default()).unwrap();
    // `program()` redirige vers <racine>/run/current-system/sw/bin quand la racine est simulée.
    a.run(&lab.root(false), &mut VecEventSink::default())
        .unwrap();
    assert_eq!(lab.calls("sgdisk").len(), 2);
}

#[test]
fn action_round_trips_through_json() {
    let a = DisksAction::FormatDisk {
        device: "/dev/sde".into(),
        label: "Data".into(),
        owner_uid: 1000,
        owner_gid: 100,
        size: 5000,
        model: Some("FREE-ANON".into()),
        serial: Some("E".into()),
    };
    let v = a.to_value();
    assert_eq!(v, free_disk());
    assert_eq!(serde_json::from_value::<DisksAction>(v).unwrap(), a);
}
