//! Action root du panneau (§4.4, §5.6) : `FormatDisk`, **immédiate**.
//!
//! Forme JSON (refus de tout champ inconnu) :
//!
//! ```json
//! {"type":"format_disk","device":"/dev/sdb","label":"Data","owner_uid":1000,
//!  "owner_gid":100,"size":500107862016,"model":"Disk","serial":"S1"}
//! ```
//!
//! Le handler **revalide tout** (spec §5.2) :
//! - à la lecture de l'action : nom de périphérique de la liste fermée
//!   (`/dev/sdX`, `vdX`, `nvmeXnY`, `mmcblkX`…), étiquette, propriétaire ;
//! - à l'exécution, sur une lecture neuve de `lsblk` : le disque existe, a la
//!   même taille, le même modèle et le même numéro de série qu'à l'affichage,
//!   n'a aucune partition montée ni swap, ne porte ni `/`, ni `/boot`, ni
//!   `/nix`, n'est pas en lecture seule.
//!
//! Puis `sgdisk` (table GPT neuve, une partition), attente de la partition
//! dans `lsblk`, `mkfs.ext4` avec étiquette et propriétaire de la racine.
//! Les programmes sont appelés par chemin absolu fixé à la compilation, en
//! `argv`, jamais par un shell.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use glfos_panel_api::{
    ActionError, EventSink, Phase, PrivilegedAction, PrivilegedHandler, Refusal, RootSystem,
    SecretStore,
};
use serde::{Deserialize, Serialize};

use crate::format::domain::{
    check_disk_among, first_partition_path, revalidate, validate_request, DiskIdentity,
    FormatRequest,
};
use crate::shared::programs::CURRENT_SYSTEM_BIN;
use crate::shared::{lsblk_args, parse_lsblk, Disk, Programs};
use crate::DESCRIPTOR;

/// Attentes de la partition créée : au plus `WAIT_TRIES` × `WAIT_STEP`.
const WAIT_TRIES: u32 = 100;
const WAIT_STEP: Duration = Duration::from_millis(100);

/// Action telle que sérialisée dans le plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum DisksAction {
    /// Formate un disque entier : GPT, une partition ext4.
    FormatDisk {
        /// `/dev/sdb`.
        device: String,
        /// Étiquette ext4 (vide : aucune).
        label: String,
        /// Propriétaire de la racine du système de fichiers.
        owner_uid: u32,
        /// Groupe propriétaire.
        owner_gid: u32,
        /// Taille affichée à l'utilisateur, en octets.
        size: u64,
        /// Modèle affiché.
        model: Option<String>,
        /// Numéro de série affiché.
        serial: Option<String>,
    },
}

impl DisksAction {
    /// Action de formatage pour une demande.
    pub fn format(request: &FormatRequest) -> Self {
        DisksAction::FormatDisk {
            device: request.device.clone(),
            label: request.label.clone(),
            owner_uid: request.owner_uid,
            owner_gid: request.owner_gid,
            size: request.identity.size,
            model: request.identity.model.clone(),
            serial: request.identity.serial.clone(),
        }
    }

    /// Valeur JSON de l'action, pour `PanelPlan::actions`.
    pub fn to_value(&self) -> serde_json::Value {
        // Invariant : chaînes et entiers, sérialisation infaillible.
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

/// Handler du panneau, confié au helper par le registre.
#[derive(Debug, Clone)]
pub struct DisksHandler {
    programs: Programs,
    /// Attendre la partition entre `sgdisk` et `mkfs.ext4` (désactivé par les
    /// tests des programmes simulés).
    wait: bool,
}

impl Default for DisksHandler {
    fn default() -> Self {
        DisksHandler {
            programs: Programs::from_build(),
            wait: true,
        }
    }
}

impl DisksHandler {
    /// Handler appelant d'autres programmes (faux `sgdisk` des tests).
    pub fn with_programs(programs: Programs) -> Self {
        DisksHandler {
            programs,
            wait: false,
        }
    }
}

impl PrivilegedHandler for DisksHandler {
    fn panel_id(&self) -> &'static str {
        DESCRIPTOR.id
    }

    fn parse(
        &self,
        action: &serde_json::Value,
        _secrets: &SecretStore,
    ) -> Result<Box<dyn PrivilegedAction>, Refusal> {
        let refuse = |reason: String| Refusal::new(DESCRIPTOR.id, reason);
        let parsed: DisksAction = serde_json::from_value(action.clone())
            .map_err(|e| refuse(format!("unknown or malformed action: {e}")))?;
        if parsed.to_value() != *action {
            return Err(refuse(String::from("unexpected fields in action")));
        }
        match parsed {
            DisksAction::FormatDisk {
                device,
                label,
                owner_uid,
                owner_gid,
                size,
                model,
                serial,
            } => {
                let request = FormatRequest {
                    device,
                    label,
                    owner_uid,
                    owner_gid,
                    identity: DiskIdentity {
                        size,
                        model,
                        serial,
                    },
                };
                validate_request(&request).map_err(|e| refuse(e.message))?;
                Ok(Box::new(FormatDisk {
                    request,
                    programs: self.programs.clone(),
                    wait: self.wait,
                }))
            }
        }
    }
}

struct FormatDisk {
    request: FormatRequest,
    programs: Programs,
    wait: bool,
}

/// Programme à lancer. Dans un bac à sable (racine simulée), **jamais** un
/// programme réel : toujours celui du dossier du système courant simulé, où les
/// tests posent leurs faux `sgdisk`, `mkfs.ext4` et `lsblk`.
fn program(sys: &dyn RootSystem, path: &Path) -> PathBuf {
    let sandboxed = sys.resolve(Path::new("/")) != Path::new("/");
    match path.file_name() {
        Some(name) if sandboxed => sys.resolve(&Path::new(CURRENT_SYSTEM_BIN).join(name)),
        _ => path.to_path_buf(),
    }
}

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

fn refuse(message: String) -> ActionError {
    ActionError::Refused(message)
}

impl FormatDisk {
    fn read_disks(&self, sys: &dyn RootSystem) -> Result<Vec<Disk>, ActionError> {
        let lsblk = program(sys, &self.programs.lsblk);
        let args: Vec<OsString> = lsblk_args().into_iter().map(OsString::from).collect();
        let out = sys.run(&lsblk, &args, None)?;
        if !out.success() {
            return Err(ActionError::Command {
                program: lsblk,
                status: format!("{:?}", out.status),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        parse_lsblk(&String::from_utf8_lossy(&out.stdout)).map_err(refuse)
    }

    fn check(
        &self,
        out: &glfos_panel_api::CommandOutput,
        program: &Path,
    ) -> Result<(), ActionError> {
        if out.success() {
            return Ok(());
        }
        Err(ActionError::Command {
            program: program.to_path_buf(),
            status: out
                .status
                .map_or_else(|| String::from("signal"), |c| c.to_string()),
            stderr: String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(1000)
                .collect(),
        })
    }

    /// Attend que `lsblk` montre la partition créée sous le disque ; refait le
    /// contrôle du disque (montage, pool) à chaque lecture.
    fn wait_for_partition(&self, sys: &dyn RootSystem, partition: &str) -> Result<(), ActionError> {
        for _ in 0..WAIT_TRIES {
            let disks = self.read_disks(sys)?;
            let disk = disks
                .iter()
                .find(|d| d.path == self.request.device)
                .ok_or_else(|| refuse(format!("{} disappeared", self.request.device)))?;
            check_disk_among(disk, &disks).map_err(|r| {
                refuse(format!(
                    "{} became unsafe during formatting: {}",
                    self.request.device,
                    r.message()
                ))
            })?;
            if disk.children.iter().any(|c| c.path == partition) {
                return Ok(());
            }
            if self.wait {
                std::thread::sleep(WAIT_STEP);
            }
        }
        Err(refuse(format!(
            "the new partition {partition} did not appear in time"
        )))
    }
}

impl PrivilegedAction for FormatDisk {
    fn describe(&self) -> String {
        let r = &self.request;
        format!(
            "Format {} ({} bytes{}) as GPT with one ext4 partition{}",
            r.device,
            r.identity.size,
            r.identity
                .model
                .as_deref()
                .map(|m| format!(", {m}"))
                .unwrap_or_default(),
            if r.label.is_empty() {
                String::new()
            } else {
                format!(", label {:?}", r.label)
            }
        )
    }

    fn phase(&self) -> Phase {
        Phase::Immediate
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        let r = &self.request;
        log.log(&self.describe());
        // 1. Revérification sur une lecture neuve. En `--dry-run`, `run`
        //    n'exécute rien : il n'y a rien à lire, on décrit seulement.
        if sys.dry_run() {
            log.log("dry run: the disk is not rechecked, nothing is executed");
        } else {
            let disks = self.read_disks(sys)?;
            revalidate(r, &disks).map_err(refuse)?;
        }
        let device = r.device.as_str();
        let partition = first_partition_path(device);
        // 2. Table GPT neuve, une partition sur tout le disque (type Linux).
        let sgdisk = program(sys, &self.programs.sgdisk);
        let zap = sys.run(&sgdisk, &os(&["--zap-all", device]), None)?;
        self.check(&zap, &sgdisk)?;
        let create = sys.run(
            &sgdisk,
            &os(&["--clear", "--new=1:0:0", "--typecode=1:8300", device]),
            None,
        )?;
        self.check(&create, &sgdisk)?;
        // 3. La partition apparaît par udev, de façon asynchrone.
        if !sys.dry_run() {
            self.wait_for_partition(sys, &partition)?;
        }
        // 4. Système de fichiers : étiquette, propriétaire de la racine.
        let mkfs = program(sys, &self.programs.mkfs_ext4);
        let owner = format!("root_owner={}:{}", r.owner_uid, r.owner_gid);
        let mut args = os(&["-q", "-F"]);
        if !r.label.is_empty() {
            args.push(OsString::from("-L"));
            args.push(OsString::from(&r.label));
        }
        args.push(OsString::from("-E"));
        args.push(OsString::from(owner));
        args.push(OsString::from(&partition));
        let made = sys.run(&mkfs, &args, None)?;
        self.check(&made, &mkfs)?;
        log.log(&format!("{device} formatted, new partition {partition}"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use glfos_panel_api::{CommandOutput, VecEventSink};

    use super::*;

    const LSBLK_BEFORE: &str = r#"{"blockdevices":[
      {"name":"sda","path":"/dev/sda","type":"disk","size":100,"model":"Sys","serial":"A","mountpoints":[null],
       "children":[{"name":"sda1","path":"/dev/sda1","type":"part","size":100,"fstype":"ext4","uuid":"r","mountpoints":["/"]}]},
      {"name":"sdb","path":"/dev/sdb","type":"disk","size":500,"model":"Usb","serial":"B","rm":true,"mountpoints":[null]},
      {"name":"sdc","path":"/dev/sdc","type":"disk","size":600,"model":"Mnt","serial":"C","mountpoints":[null],
       "children":[{"name":"sdc1","path":"/dev/sdc1","type":"part","size":600,"fstype":"ext4","uuid":"m","mountpoints":["/media/m"]}]}
    ]}"#;

    /// `lsblk` simulé : montre `sdb1` une fois `sgdisk` appelé.
    struct FakeRoot {
        dry: bool,
        calls: RefCell<Vec<String>>,
        lsblk: RefCell<BTreeMap<u8, String>>,
        sgdisk_done: RefCell<bool>,
        fail_on: Option<&'static str>,
    }

    impl FakeRoot {
        fn new() -> Self {
            FakeRoot {
                dry: false,
                calls: RefCell::default(),
                lsblk: RefCell::default(),
                sgdisk_done: RefCell::new(false),
                fail_on: None,
            }
        }
    }

    impl RootSystem for FakeRoot {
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
            Err(ActionError::NotImplemented("write_file"))
        }
        fn remove_file(&self, _: &Path) -> Result<(), ActionError> {
            Err(ActionError::NotImplemented("remove_file"))
        }
        fn create_dir_all(&self, _: &Path, _: u32) -> Result<(), ActionError> {
            Err(ActionError::NotImplemented("create_dir_all"))
        }
        fn run(
            &self,
            program: &Path,
            args: &[OsString],
            _: Option<&[u8]>,
        ) -> Result<CommandOutput, ActionError> {
            let name = program.file_name().unwrap().to_string_lossy().into_owned();
            let line = format!(
                "{name} {}",
                args.iter()
                    .map(|a| a.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            self.calls.borrow_mut().push(line);
            if self.fail_on == Some("sgdisk") && name == "sgdisk" {
                return Ok(CommandOutput {
                    status: Some(2),
                    stdout: vec![],
                    stderr: b"boom".to_vec(),
                });
            }
            let mut out = CommandOutput {
                status: Some(0),
                ..CommandOutput::default()
            };
            if name == "sgdisk" {
                *self.sgdisk_done.borrow_mut() = true;
            }
            if name == "lsblk" {
                let mut text = LSBLK_BEFORE.to_owned();
                if *self.sgdisk_done.borrow() {
                    text = text.replace(
                        r#""serial":"B","rm":true,"mountpoints":[null]}"#,
                        r#""serial":"B","rm":true,"mountpoints":[null],"children":[{"name":"sdb1","path":"/dev/sdb1","type":"part","size":499,"mountpoints":[null]}]}"#,
                    );
                }
                out.stdout = text.into_bytes();
            }
            let _ = &self.lsblk;
            Ok(out)
        }
        fn resolve(&self, path: &Path) -> PathBuf {
            PathBuf::from("/sandbox").join(path.strip_prefix("/").unwrap_or(path))
        }
    }

    fn handler() -> DisksHandler {
        DisksHandler::with_programs(Programs::in_dir("/bin-test"))
    }

    fn action(device: &str) -> serde_json::Value {
        serde_json::json!({"type":"format_disk","device":device,"label":"Data","owner_uid":1000,
            "owner_gid":100,"size":500,"model":"Usb","serial":"B"})
    }

    fn parse(value: serde_json::Value) -> Result<Box<dyn PrivilegedAction>, Refusal> {
        handler().parse(&value, &SecretStore::default())
    }

    #[test]
    fn formats_an_idle_disk() {
        let a = parse(action("/dev/sdb")).unwrap();
        assert_eq!(a.phase(), Phase::Immediate);
        let root = FakeRoot::new();
        a.run(&root, &mut VecEventSink::default()).unwrap();
        let calls = root.calls.borrow();
        assert_eq!(
            calls[0],
            "lsblk --json -b -o ".to_owned() + crate::shared::LSBLK_COLUMNS
        );
        assert!(calls.contains(&"sgdisk --zap-all /dev/sdb".to_owned()));
        assert!(calls.contains(&"sgdisk --clear --new=1:0:0 --typecode=1:8300 /dev/sdb".to_owned()));
        assert_eq!(
            calls.last().unwrap(),
            "mkfs.ext4 -q -F -L Data -E root_owner=1000:100 /dev/sdb1"
        );
        // Aucun appel avant la revérification.
        assert!(calls[0].starts_with("lsblk"));
    }

    #[test]
    fn mounted_system_missing_and_changed_disks_are_refused_before_any_write() {
        for (device, size) in [("/dev/sda", 100u64), ("/dev/sdc", 600), ("/dev/sdz", 1)] {
            let mut v = action(device);
            v["size"] = size.into();
            v["model"] = serde_json::Value::Null;
            v["serial"] = serde_json::Value::Null;
            let a = parse(v).unwrap();
            let root = FakeRoot::new();
            assert!(
                a.run(&root, &mut VecEventSink::default()).is_err(),
                "{device}"
            );
            assert!(
                root.calls.borrow().iter().all(|c| c.starts_with("lsblk")),
                "{device}: {:?}",
                root.calls.borrow()
            );
        }
        // Le disque a changé depuis l'affichage.
        let mut v = action("/dev/sdb");
        v["size"] = 501.into();
        let root = FakeRoot::new();
        let err = parse(v)
            .unwrap()
            .run(&root, &mut VecEventSink::default())
            .unwrap_err();
        assert!(err.to_string().contains("changed"), "{err}");
        assert_eq!(root.calls.borrow().len(), 1);
    }

    #[test]
    fn a_failing_sgdisk_stops_before_mkfs() {
        let mut root = FakeRoot::new();
        root.fail_on = Some("sgdisk");
        let a = parse(action("/dev/sdb")).unwrap();
        assert!(a.run(&root, &mut VecEventSink::default()).is_err());
        assert!(root.calls.borrow().iter().all(|c| !c.starts_with("mkfs")));
    }

    #[test]
    fn dry_run_does_not_need_lsblk_output() {
        let mut root = FakeRoot::new();
        root.dry = true;
        let a = parse(action("/dev/sdb")).unwrap();
        a.run(&root, &mut VecEventSink::default()).unwrap();
        assert!(root.calls.borrow().iter().all(|c| !c.starts_with("lsblk")));
    }

    #[test]
    fn hostile_actions_are_refused_at_parse_time() {
        for device in [
            "/dev/sda1",
            "../dev/sdb",
            "/dev/sdb ",
            "/dev/sdb\n",
            "/dev/null",
            "/etc/passwd",
            "sdb",
            "",
            "/dev/mapper/root",
            "/dev/sdb; rm -rf /",
            "-rf",
            "/dev/disk/by-id/usb",
        ] {
            assert!(parse(action(device)).is_err(), "{device:?}");
        }
        let mut v = action("/dev/sdb");
        v["label"] = "x".repeat(40).into();
        assert!(parse(v).is_err());
        let mut v = action("/dev/sdb");
        v["owner_uid"] = 70000.into();
        assert!(parse(v).is_err());
        for value in [
            serde_json::json!({"type":"format_disk"}),
            serde_json::json!({"type":"format_disk","device":"/dev/sdb","label":"","owner_uid":1,"owner_gid":1,"size":1,"model":null,"serial":null,"force":true}),
            serde_json::json!({"type":"wipe"}),
            serde_json::json!("format"),
        ] {
            assert!(parse(value.clone()).is_err(), "{value}");
        }
    }

    #[test]
    fn actions_round_trip_through_json() {
        let request = FormatRequest {
            device: "/dev/nvme1n1".into(),
            label: String::new(),
            owner_uid: 1000,
            owner_gid: 100,
            identity: DiskIdentity {
                size: 1,
                model: None,
                serial: None,
            },
        };
        assert!(parse(DisksAction::format(&request).to_value()).is_ok());
    }
}
