//! Actions root du panneau Utilisateurs : `prepare_account`, `release_accounts`,
//! `finish_removals` (spec §6.5, §8.1). Entrées hostiles envoyées au
//! `PrivilegedHandler` ; système factice (`RootSystem`), jamais useradd, passwd ni
//! mkpasswd réels.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use glfos_panel_api::{
    ActionError, CommandOutput, Phase, PrivilegedAction, PrivilegedHandler, RootSystem, Secret,
    SecretId, SecretStore, VecEventSink,
};
use glfos_panel_users::privileged::{UsersHandler, MKPASSWD};
use secrecy::SecretString;
use serde_json::json;

const PASSWORD: &str = "SENTINEL-DO-NOT-LEAK-7f3a";
const FAKE_HASH: &str = "$y$j9T$fakefakefake$fakefakefakefakefakefakefakefakefake";
const PASSWD: &str = "root:x:0:0::/root:/bin/bash\n\
    glfuser:x:1000:100::/home/glfuser:/bin/bash\n\
    alice:x:1001:100::/home/alice:/bin/bash\n\
    bob:x:1002:100::/home/bob:/bin/bash\n\
    sshd:x:993:993::/var/empty:/bin/nologin\n\
    nobody:x:65534:65534::/var/empty:/bin/nologin\n\
    svc:x:1500:100::/home/svc:/bin/nologin\n";
const GROUP: &str = "root:x:0:\nwheel:x:1:glfuser,alice\nusers:x:100:\n";
const HASH_DIR: &str = "/var/lib/glf-customizer/accounts";

type Responder = Box<dyn Fn(&Path, &[OsString]) -> CommandOutput>;

/// Programme lancé, arguments et entrée standard éventuelle.
type Command = (PathBuf, Vec<String>, Option<Vec<u8>>);

struct Root {
    files: RefCell<BTreeMap<PathBuf, (Vec<u8>, u32)>>,
    commands: RefCell<Vec<Command>>,
    respond: Responder,
    dry: bool,
}

fn out(status: i32, stdout: &str) -> CommandOutput {
    CommandOutput {
        status: Some(status),
        stdout: stdout.as_bytes().to_vec(),
        ..CommandOutput::default()
    }
}

impl Root {
    fn new() -> Self {
        let r = Root {
            files: RefCell::default(),
            commands: RefCell::default(),
            respond: Box::new(|_, _| out(0, "")),
            dry: false,
        };
        r.put("/etc/passwd", PASSWD);
        r.put("/etc/group", GROUP);
        // Appelant connu (compte de service, jamais supprimé ici) : sans lui, la garde refuse (BUG-INTEG-00-008).
        r.put("/proc/self/loginuid", "1500\n");
        r
    }
    fn put(&self, path: &str, content: &str) {
        self.files
            .borrow_mut()
            .insert(path.into(), (content.as_bytes().to_vec(), 0o644));
    }
    fn hash_of(&self, name: &str) {
        self.put(
            &format!("{HASH_DIR}/{name}.hash"),
            &format!("{FAKE_HASH}\n"),
        );
    }
    fn has(&self, path: &str) -> bool {
        self.files.borrow().contains_key(Path::new(path))
    }
    fn ran(&self, program: &str) -> Vec<Vec<String>> {
        let name = Path::new(program).file_name().unwrap().to_owned();
        self.commands
            .borrow()
            .iter()
            .filter(|(p, _, _)| p.file_name() == Some(&name))
            .map(|(_, a, _)| a.clone())
            .collect()
    }
    fn hashing(mut self) -> Self {
        self.respond = Box::new(|program, _| {
            if program == Path::new(MKPASSWD) {
                out(0, &format!("{FAKE_HASH}\n"))
            } else {
                out(0, "")
            }
        });
        self
    }
}

impl RootSystem for Root {
    fn dry_run(&self) -> bool {
        self.dry
    }
    fn read_file(&self, path: &Path) -> Result<Option<Vec<u8>>, ActionError> {
        Ok(self.files.borrow().get(path).map(|(c, _)| c.clone()))
    }
    fn write_file(
        &self,
        path: &Path,
        contents: &[u8],
        mode: u32,
        _: Option<(u32, u32)>,
    ) -> Result<(), ActionError> {
        self.files
            .borrow_mut()
            .insert(path.to_path_buf(), (contents.to_vec(), mode));
        Ok(())
    }
    fn remove_file(&self, path: &Path) -> Result<(), ActionError> {
        self.files.borrow_mut().remove(path);
        Ok(())
    }
    fn create_dir_all(&self, _: &Path, _: u32) -> Result<(), ActionError> {
        Ok(())
    }
    fn run(
        &self,
        program: &Path,
        args: &[OsString],
        stdin: Option<&[u8]>,
    ) -> Result<CommandOutput, ActionError> {
        self.commands.borrow_mut().push((
            program.to_path_buf(),
            args.iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect(),
            stdin.map(<[u8]>::to_vec),
        ));
        Ok((self.respond)(program, args))
    }
    fn resolve(&self, path: &Path) -> PathBuf {
        path.to_path_buf()
    }
}

fn store(id: &str, value: &str) -> SecretStore {
    let mut s = SecretStore::default();
    s.insert(Secret::new(
        SecretId::new(id).unwrap(),
        SecretString::from(value.to_owned()),
    ));
    s
}

fn parse(
    v: serde_json::Value,
    s: &SecretStore,
) -> Result<Box<dyn PrivilegedAction>, glfos_panel_api::Refusal> {
    UsersHandler.parse(&v, s)
}

fn prepare(name: &str) -> serde_json::Value {
    json!({"type": "prepare_account", "name": name, "secret": format!("account:{name}")})
}

fn release(accounts: &[(&str, bool)]) -> serde_json::Value {
    json!({"type": "release_accounts", "accounts": accounts.iter()
        .map(|(n, h)| json!({"name": n, "delete_home": h})).collect::<Vec<_>>()})
}

fn finish(names: &[&str]) -> serde_json::Value {
    json!({"type": "finish_removals", "names": names})
}

fn run(a: &dyn PrivilegedAction, r: &Root) -> (Result<(), ActionError>, String) {
    let mut log = VecEventSink::default();
    let res = a.run(r, &mut log);
    (res, format!("{:?}", log.events))
}

const HOSTILE: &[&str] = &[
    "root",
    "nixbld1",
    "nixbld42",
    "systemd-network",
    "",
    "Alice",
    "a b",
    "../etc",
    "a/b",
    "a:b",
    "a\"b",
    "a;b",
    "$(id)",
    "-rf",
    "a\nb",
    "a\0b",
    "é",
    ".hidden",
    "wheel-or-not$",
];

// ---------- 1. refus à l'analyse ----------

#[test]
fn hostile_names_are_refused_by_every_action() {
    let secrets = store("account:x", PASSWORD);
    for name in HOSTILE {
        assert!(
            parse(release(&[(name, false)]), &secrets).is_err(),
            "release {name:?}"
        );
        assert!(parse(finish(&[name]), &secrets).is_err(), "finish {name:?}");
        let v = json!({"type": "prepare_account", "name": name, "secret": "account:x"});
        assert!(parse(v, &secrets).is_err(), "prepare {name:?}");
    }
    let long = "a".repeat(33);
    assert!(parse(release(&[(&long, false)]), &secrets).is_err());
}

#[test]
fn malformed_actions_are_refused() {
    let secrets = store("account:dave", PASSWORD);
    for v in [
        json!({"type": "useradd", "name": "dave"}),
        json!({"type": "prepare_account", "name": "dave"}),
        json!({"type": "prepare_account", "name": "dave", "secret": "account:dave", "shell": "/bin/sh"}),
        json!({"type": "release_accounts", "accounts": []}),
        json!({"type": "release_accounts", "accounts": [{"name": "bob"}]}),
        json!({"type": "finish_removals", "names": []}),
        json!({"type": "finish_removals", "names": ["bob", "bob"]}),
        json!({"type": "finish_removals", "names": "bob"}),
        json!(null),
        json!("prepare_account"),
    ] {
        assert!(parse(v.clone(), &secrets).is_err(), "{v}");
    }
    let many: Vec<String> = (0..100).map(|i| format!("user{i}")).collect();
    let names: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(parse(finish(&names), &secrets).is_err(), "liste démesurée");
}

#[test]
fn a_secret_of_another_account_cannot_be_diverted() {
    let secrets = store("account:eve", PASSWORD);
    let v = json!({"type": "prepare_account", "name": "dave", "secret": "account:eve"});
    assert!(parse(v, &secrets).is_err());
    // Secret absent.
    assert!(parse(prepare("dave"), &SecretStore::default()).is_err());
}

#[test]
fn a_weak_password_is_refused_without_echoing_it() {
    for bad in ["short", "pass\nword-long", &"x".repeat(300)] {
        let secrets = store("account:dave", bad);
        let err = parse(prepare("dave"), &secrets).err().unwrap();
        assert!(!format!("{err:?} {err}").contains(bad), "{bad:?}");
    }
}

// ---------- 1. refus à l'exécution (Release) ----------

fn release_of(names: &[(&str, bool)]) -> Box<dyn PrivilegedAction> {
    parse(release(names), &SecretStore::default()).unwrap()
}

#[test]
fn system_and_login_less_accounts_are_never_deleted() {
    for name in ["svc", "svcsys", "svcfalse"] {
        let root = Root::new();
        root.put(
            "/etc/passwd",
            &format!("{PASSWD}svcsys:x:500:100::/home/svcsys:/bin/bash\nsvcfalse:x:1600:100::/home/svcfalse:/bin/false\n"),
        );
        root.hash_of(name);
        // Nom admis par le motif, mais pas un compte humain (shell nologin/false, UID système).
        let (r, _) = run(release_of(&[(name, true)]).as_ref(), &root);
        assert!(matches!(r, Err(ActionError::Refused(_))), "{name}: {r:?}");
        assert!(!root.has(&format!("{HASH_DIR}/{name}.removal")));
    }
}

#[test]
fn an_account_missing_from_passwd_is_refused() {
    let root = Root::new();
    root.hash_of("zed");
    let (r, _) = run(release_of(&[("zed", false)]).as_ref(), &root);
    assert!(matches!(r, Err(ActionError::Refused(_))), "{r:?}");
}

#[test]
fn the_account_of_the_caller_cannot_be_deleted() {
    let root = Root::new();
    root.hash_of("alice");
    root.put("/proc/self/loginuid", "1001\n");
    let (r, _) = run(release_of(&[("alice", true)]).as_ref(), &root);
    assert!(matches!(r, Err(ActionError::Refused(m)) if m.contains("caller")));
    assert!(root.ran("pkill").is_empty());
}

/// BUG-INTEG-00-008 : sans appelant connu (loginuid absent, non numérique ou
/// 4294967295), aucune garde « compte courant » ne peut s'appliquer : le
/// contrat est l'échec fermé, pour tout compte.
fn set_loginuid(root: &Root, loginuid: Option<&str>) {
    match loginuid {
        Some(text) => root.put("/proc/self/loginuid", text),
        None => {
            root.files
                .borrow_mut()
                .remove(Path::new("/proc/self/loginuid"));
        }
    }
}

#[test]
fn an_unknown_caller_fails_closed_for_release_and_finish() {
    for loginuid in [None, Some("4294967295\n"), Some("garbage\n"), Some("")] {
        for name in ["alice", "bob"] {
            let root = Root::new();
            root.hash_of(name);
            set_loginuid(&root, loginuid);
            let (r, _) = run(release_of(&[(name, true)]).as_ref(), &root);
            assert!(
                matches!(&r, Err(ActionError::Refused(m)) if m.contains("caller unknown")),
                "{loginuid:?} {name}: {r:?}"
            );
            assert!(!root.has(&format!("{HASH_DIR}/{name}.removal")));
            assert!(root.ran("pkill").is_empty());
        }
        // FinishRemovals : le dossier personnel est gardé, rien n'est tué ni effacé.
        let root = stat_ok(removed_root(true));
        set_loginuid(&root, loginuid);
        let (r, log) = run(finish_of(&["bob"]).as_ref(), &root);
        r.unwrap();
        assert!(log.contains("kept"), "{loginuid:?}: {log}");
        assert!(root.ran("rm").is_empty() && root.ran("pkill").is_empty());
    }
}

#[test]
fn the_last_administrator_cannot_be_deleted() {
    let root = Root::new();
    root.hash_of("glfuser");
    root.hash_of("alice");
    let (r, _) = run(
        release_of(&[("glfuser", false), ("alice", false)]).as_ref(),
        &root,
    );
    assert!(matches!(r, Err(ActionError::Refused(m)) if m.contains("administrator")));
    assert!(!root.has(&format!("{HASH_DIR}/alice.removal")));
    // Un seul des deux : permis.
    let root = Root::new();
    root.hash_of("alice");
    let (r, _) = run(release_of(&[("alice", false)]).as_ref(), &root);
    r.unwrap();
}

#[test]
fn only_accounts_created_by_the_control_center_are_deleted() {
    // bob n'a pas d'empreinte : il vient de configuration.nix ou d'ailleurs.
    let root = Root::new();
    let (r, _) = run(release_of(&[("bob", true)]).as_ref(), &root);
    assert!(matches!(r, Err(ActionError::Refused(_))), "{r:?}");
}

#[test]
fn a_personal_folder_elsewhere_than_home_is_refused() {
    let root = Root::new();
    root.put(
        "/etc/passwd",
        &PASSWD.replace("bob:x:1002:100::/home/bob", "bob:x:1002:100::/etc"),
    );
    root.hash_of("bob");
    let (r, _) = run(release_of(&[("bob", true)]).as_ref(), &root);
    assert!(matches!(r, Err(ActionError::Refused(_))), "{r:?}");
}

#[test]
fn one_refused_account_stops_the_whole_batch() {
    let root = Root::new();
    root.hash_of("bob");
    let (r, _) = run(
        release_of(&[("bob", false), ("svc", false)]).as_ref(),
        &root,
    );
    assert!(r.is_err());
    assert!(
        !root.has(&format!("{HASH_DIR}/bob.removal")),
        "tout ou rien"
    );
}

#[test]
fn release_records_the_uid_and_touches_nothing_else() {
    let root = Root::new();
    root.hash_of("bob");
    let a = release_of(&[("bob", true)]);
    assert_eq!(a.phase(), Phase::BeforeRebuild);
    run(a.as_ref(), &root).0.unwrap();
    let marker = root.files.borrow()[Path::new(&format!("{HASH_DIR}/bob.removal"))].clone();
    assert_eq!(String::from_utf8(marker.0).unwrap(), "uid=1002\nhome=1\n");
    assert_eq!(marker.1, 0o600);
    assert!(
        root.has(&format!("{HASH_DIR}/bob.hash")),
        "l'empreinte reste jusqu'après la reconstruction"
    );
    assert!(
        root.commands.borrow().is_empty(),
        "aucun processus arrêté avant la reconstruction"
    );
}

#[test]
fn dry_run_writes_and_runs_nothing() {
    let mut root = Root::new().hashing();
    root.dry = true;
    root.hash_of("bob");
    let before = root.files.borrow().len();
    run(release_of(&[("bob", true)]).as_ref(), &root).0.unwrap();
    run(
        parse(finish(&["bob"]), &SecretStore::default())
            .unwrap()
            .as_ref(),
        &root,
    )
    .0
    .unwrap();
    let a = parse(prepare("dave"), &store("account:dave", PASSWORD)).unwrap();
    run(a.as_ref(), &root).0.unwrap();
    assert_eq!(root.files.borrow().len(), before);
    assert!(root.commands.borrow().is_empty());
}

// ---------- finish_removals ----------

fn finish_of(names: &[&str]) -> Box<dyn PrivilegedAction> {
    parse(finish(names), &SecretStore::default()).unwrap()
}

/// Compte supprimé : absent de `/etc/passwd`, marqueur et empreinte présents.
fn removed_root(delete_home: bool) -> Root {
    let root = Root::new();
    root.put(
        "/etc/passwd",
        &PASSWD.replace("bob:x:1002:100::/home/bob:/bin/bash\n", ""),
    );
    root.hash_of("bob");
    root.put(
        &format!("{HASH_DIR}/bob.removal"),
        &format!("uid=1002\nhome={}\n", u8::from(delete_home)),
    );
    root.put(
        "/proc/self/mountinfo",
        "1 0 0:1 / / rw - ext4 /dev/sda1 rw\n",
    );
    root
}

fn stat_ok(mut root: Root) -> Root {
    root.respond = Box::new(|program, args| {
        let name = program
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        match name.as_deref() {
            Some("stat") => out(0, "directory 1002\n"),
            Some("pgrep") => out(1, ""),
            _ => {
                let _ = args;
                out(0, "")
            }
        }
    });
    root
}

#[test]
fn finish_removes_the_hash_and_the_folder_only_when_every_guard_holds() {
    let root = stat_ok(removed_root(true));
    let a = finish_of(&["bob"]);
    assert_eq!(a.phase(), Phase::AfterRebuild);
    run(a.as_ref(), &root).0.unwrap();
    assert!(!root.has(&format!("{HASH_DIR}/bob.hash")));
    assert!(!root.has(&format!("{HASH_DIR}/bob.removal")));
    let rm = root.ran("rm");
    assert_eq!(rm.len(), 1);
    assert_eq!(
        rm[0],
        [
            "-rf",
            "--one-file-system",
            "--preserve-root",
            "--",
            "/home/bob"
        ]
    );
}

#[test]
fn the_folder_is_kept_when_it_is_not_a_directory_of_the_deleted_uid() {
    for stat in [
        "symbolic link 1002\n",
        "directory 0\n",
        "directory 1001\n",
        "",
    ] {
        let mut root = removed_root(true);
        let stat = stat.to_owned();
        root.respond =
            Box::new(
                move |program, _| match program.file_name().and_then(|n| n.to_str()) {
                    Some("stat") => out(0, &stat),
                    Some("pgrep") => out(1, ""),
                    _ => out(0, ""),
                },
            );
        let (r, log) = run(finish_of(&["bob"]).as_ref(), &root);
        r.unwrap();
        assert!(root.ran("rm").is_empty(), "{log}");
        assert!(log.contains("kept"), "{log}");
    }
}

#[test]
fn the_folder_is_kept_when_the_account_still_exists() {
    // Le compte existe jusqu'au redémarrage : rien n'est effacé.
    let root = stat_ok(removed_root(true));
    root.put("/etc/passwd", PASSWD);
    run(finish_of(&["bob"]).as_ref(), &root).0.unwrap();
    assert!(root.ran("rm").is_empty());
    assert!(root.ran("pkill").is_empty());
}

#[test]
fn keeping_the_folder_never_deletes_it() {
    let root = stat_ok(removed_root(false));
    run(finish_of(&["bob"]).as_ref(), &root).0.unwrap();
    assert!(root.ran("rm").is_empty());
    assert!(
        !root.has(&format!("{HASH_DIR}/bob.hash")),
        "l'empreinte est retirée"
    );
}

#[test]
fn processes_are_chosen_by_real_uid_of_the_deleted_account_only() {
    let mut root = removed_root(true);
    let count = RefCell::new(0);
    let _ = &count;
    // pgrep répond « il reste des processus » une fois puis plus rien.
    let seen = std::rc::Rc::new(std::cell::Cell::new(0));
    let s = seen.clone();
    root.respond = Box::new(
        move |program, _| match program.file_name().and_then(|n| n.to_str()) {
            Some("stat") => out(0, "directory 1002\n"),
            Some("pgrep") => {
                s.set(s.get() + 1);
                out(if s.get() == 1 { 0 } else { 1 }, "")
            }
            _ => out(0, ""),
        },
    );
    run(finish_of(&["bob"]).as_ref(), &root).0.unwrap();
    let pkill = root.ran("pkill");
    assert!(!pkill.is_empty());
    for args in &pkill {
        assert_eq!(args[1], "-U", "{args:?}");
        assert_eq!(args[2], "1002", "{args:?}");
    }
    for args in root.ran("pgrep") {
        assert_eq!(args, ["-U", "1002"]);
    }
}

#[test]
fn session_mounts_are_chosen_by_type_and_strict_prefix() {
    let mut root = removed_root(true);
    root.put(
        "/proc/self/mountinfo",
        "36 25 0:30 / /home/bob/.gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
         37 25 0:31 / /home/bob/.gvfs/deep rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
         39 25 0:33 / /home/bobby/.gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
         40 25 0:34 / /home/alice/.gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
         41 25 0:35 / /home/bob rw - fuse.gvfsd-fuse gvfsd-fuse rw\n",
    );
    root.respond = Box::new(
        |program, _| match program.file_name().and_then(|n| n.to_str()) {
            Some("stat") => out(0, "directory 1002\n"),
            Some("pgrep") => out(1, ""),
            _ => out(0, ""),
        },
    );
    run(finish_of(&["bob"]).as_ref(), &root).0.unwrap();
    let umount = root.ran("umount");
    assert_eq!(
        umount,
        [["/home/bob/.gvfs/deep"], ["/home/bob/.gvfs"]],
        "du plus profond au moins profond, jamais bobby/alice/le dossier lui-même"
    );
}

#[test]
fn a_real_mount_below_the_home_keeps_the_folder() {
    let mut root = removed_root(true);
    root.put(
        "/proc/self/mountinfo",
        "38 25 0:32 / /home/bob/disk rw - ext4 /dev/sdb1 rw\n",
    );
    root.respond = Box::new(
        |program, _| match program.file_name().and_then(|n| n.to_str()) {
            Some("stat") => out(0, "directory 1002\n"),
            Some("pgrep") => out(1, ""),
            _ => out(0, ""),
        },
    );
    let (r, log) = run(finish_of(&["bob"]).as_ref(), &root);
    r.unwrap();
    assert!(root.ran("rm").is_empty(), "{log}");
    assert!(root.ran("umount").is_empty());
}

#[test]
fn a_forged_marker_cannot_make_the_helper_touch_a_system_uid() {
    for marker in [
        "uid=0\nhome=1\n",
        "uid=999\nhome=1\n",
        "uid=65534\nhome=1\n",
        "uid=1002\nhome=2\n",
        "garbage",
        "uid=1002\n",
    ] {
        let root = stat_ok(removed_root(true));
        root.put(&format!("{HASH_DIR}/bob.removal"), marker);
        let (r, _) = run(finish_of(&["bob"]).as_ref(), &root);
        r.unwrap();
        assert!(root.ran("rm").is_empty(), "{marker:?}");
        assert!(root.ran("pkill").is_empty(), "{marker:?}");
    }
}

#[test]
fn finish_without_a_marker_does_nothing() {
    let root = Root::new();
    root.hash_of("bob");
    run(finish_of(&["bob"]).as_ref(), &root).0.unwrap();
    assert!(
        root.has(&format!("{HASH_DIR}/bob.hash")),
        "suppression non préparée : l'empreinte reste"
    );
    assert!(root.commands.borrow().is_empty());
}

// ---------- 2. mot de passe ----------

#[test]
fn the_password_goes_through_stdin_only_and_the_hash_file_is_private() {
    let root = Root::new().hashing();
    let a = parse(prepare("dave"), &store("account:dave", PASSWORD)).unwrap();
    assert_eq!(a.phase(), Phase::BeforeRebuild);
    assert!(!a.describe().contains(PASSWORD));
    let _ = &a;
    let (r, log) = run(a.as_ref(), &root);
    r.unwrap();
    // mkpasswd : argv sans mot de passe, mot de passe sur l'entrée standard seulement.
    let commands = root.commands.borrow();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].0, Path::new(MKPASSWD));
    assert_eq!(commands[0].1, ["-m", "yescrypt", "--stdin"]);
    assert_eq!(
        commands[0].2.as_deref(),
        Some(format!("{PASSWORD}\n").as_bytes())
    );
    // Seul fichier écrit : l'empreinte factice, en 0600.
    let files = root.files.borrow();
    let (content, mode) = &files[Path::new(&format!("{HASH_DIR}/dave.hash"))];
    assert_eq!(*mode, 0o600);
    assert_eq!(content, format!("{FAKE_HASH}\n").as_bytes());
    for (path, (bytes, _)) in files.iter() {
        assert!(
            !String::from_utf8_lossy(bytes).contains(PASSWORD),
            "mot de passe dans {}",
            path.display()
        );
    }
    assert!(!log.contains(PASSWORD), "{log}");
}

#[test]
fn a_failing_mkpasswd_never_echoes_the_password() {
    let mut root = Root::new();
    root.respond = Box::new(|_, _| CommandOutput {
        status: Some(1),
        stdout: PASSWORD.as_bytes().to_vec(),
        stderr: PASSWORD.as_bytes().to_vec(),
    });
    let a = parse(prepare("dave"), &store("account:dave", PASSWORD)).unwrap();
    let (r, log) = run(a.as_ref(), &root);
    let err = format!(
        "{:?} {}",
        r,
        r.as_ref()
            .err()
            .map(ToString::to_string)
            .unwrap_or_default()
    );
    assert!(r.is_err());
    assert!(!err.contains(PASSWORD), "{err}");
    assert!(!log.contains(PASSWORD), "{log}");
    assert!(!root.has(&format!("{HASH_DIR}/dave.hash")));
}

#[test]
fn an_unexpected_hash_is_never_written() {
    for bad in [
        "",
        "plain",
        "$6$salt$hash",
        "$y$ok\nsecond",
        &format!("$y${}", "a".repeat(600)),
    ] {
        let mut root = Root::new();
        let bad = bad.to_owned();
        root.respond = Box::new(move |_, _| out(0, &bad));
        let a = parse(prepare("dave"), &store("account:dave", PASSWORD)).unwrap();
        let (r, _) = run(a.as_ref(), &root);
        assert!(r.is_err());
        assert!(!root.has(&format!("{HASH_DIR}/dave.hash")));
    }
}

#[test]
fn an_existing_account_is_never_given_a_new_password() {
    let root = Root::new().hashing();
    for name in ["alice", "glfuser", "bob"] {
        let a = parse(prepare(name), &store(&format!("account:{name}"), PASSWORD)).unwrap();
        let (r, _) = run(a.as_ref(), &root);
        assert!(matches!(r, Err(ActionError::Refused(_))), "{name}");
    }
    assert!(root.commands.borrow().is_empty());
}

#[test]
fn the_panel_secret_matches_the_action_secret_id() {
    use glfos_panel_users::privileged::UserAction;
    let id = UserAction::password_secret_id("dave").unwrap();
    assert_eq!(id.to_string(), "account:dave");
    let v = UserAction::PrepareAccount {
        name: "dave".into(),
        secret: id,
    }
    .to_value();
    assert_eq!(v, prepare("dave"));
}

#[test]
fn system_account_names_are_refused_at_parse_time() {
    for name in ["sshd", "nobody", "root", "nixbld7", "systemd-resolve"] {
        let r = parse(release(&[(name, true)]), &SecretStore::default());
        // Réservés : refusés dès l'analyse. Sinon, refusés à l'exécution (voir plus haut).
        if let Ok(a) = r {
            let root = Root::new();
            root.hash_of(name);
            assert!(run(a.as_ref(), &root).0.is_err(), "{name}");
        }
    }
}
