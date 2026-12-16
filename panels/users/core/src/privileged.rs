//! Actions root du panneau (§5, §4.3) : empreintes de mots de passe et
//! suppression de comptes avec garde-fous. Typées et validées ; le helper les
//! exécute sans jamais recevoir de commande ni de chemin libre.
//!
//! - `PrepareAccount` (avant la reconstruction) : hache le mot de passe en
//!   root (`mkpasswd`, entrée standard) et écrit l'empreinte `0600` dans
//!   `/var/lib/glf-customizer/accounts/<compte>.hash`, que NixOS lit à la
//!   création du compte (`hashedPasswordFile`) ;
//! - `ReleaseAccounts` (avant) : revérifie chaque suppression et note l'UID et
//!   la décision sur le dossier personnel dans `<compte>.removal` ;
//! - `FinishRemovals` (après) : retire l'empreinte et, si demandé, libère puis
//!   efface le dossier personnel quand toutes les gardes tiennent.
//!
//! Les mots de passe arrivent par le magasin de secrets (entrée standard du
//! helper) et ne sont jamais dans un fichier temporaire, un argument, un
//! journal ou un message d'erreur.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use glfos_customized::accounts::{hash_path, is_account_name, is_reserved, ADMIN_GROUP, HASH_DIR};
use glfos_panel_api::{
    ActionError, EventSink, Phase, PrivilegedAction, PrivilegedHandler, Refusal, RootSystem,
    SecretId, SecretStore,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};

use crate::accounts::domain::password_problem;
use crate::home::domain::{mounts_under, session_mounts_under};
use crate::DESCRIPTOR;

/// Dossier des comptes humains.
pub const HOME_ROOT: &str = "/home";
/// Premier UID des comptes humains.
const UID_MIN: u32 = 1000;
/// Dernier UID des comptes humains (convention NixOS).
const UID_MAX: u32 = 59_999;
/// Au plus ce nombre de comptes par action.
const MAX_ACCOUNTS: usize = 64;
/// Borne de la sortie de `mkpasswd` acceptée.
const HASH_MAX: usize = 512;
/// Attente bornée de la fin des processus : 20 x 100 ms après SIGTERM.
const STOP_POLLS: u32 = 20;
#[cfg(not(test))]
const STOP_POLL: Duration = Duration::from_millis(100);
#[cfg(test)]
const STOP_POLL: Duration = Duration::from_millis(1);

macro_rules! program {
    ($env:literal, $fallback:literal) => {
        match option_env!($env) {
            Some(path) => path,
            None => $fallback,
        }
    };
}

/// `mkpasswd` du paquet `mkpasswd`, chemin du store fixé à la compilation
/// (`GLFOS_CC_MKPASSWD`, §8.1).
pub const MKPASSWD: &str = program!("GLFOS_CC_MKPASSWD", "/run/current-system/sw/bin/mkpasswd");
const LOGINCTL: &str = program!("GLFOS_CC_LOGINCTL", "/run/current-system/sw/bin/loginctl");
const PKILL: &str = program!("GLFOS_CC_PKILL", "/run/current-system/sw/bin/pkill");
const PGREP: &str = program!("GLFOS_CC_PGREP", "/run/current-system/sw/bin/pgrep");
const UMOUNT: &str = program!("GLFOS_CC_UMOUNT", "/run/current-system/sw/bin/umount");
const STAT: &str = program!("GLFOS_CC_STAT", "/run/current-system/sw/bin/stat");
const RM: &str = program!("GLFOS_CC_RM", "/run/current-system/sw/bin/rm");

/// Suppression demandée pour un compte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Removal {
    /// Compte.
    pub name: String,
    /// Effacer aussi son dossier personnel.
    pub delete_home: bool,
}

/// Une action du panneau, telle qu'elle voyage dans le plan (JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum UserAction {
    /// Prépare l'empreinte du mot de passe d'un compte à créer.
    PrepareAccount {
        /// Compte à créer.
        name: String,
        /// Identifiant du secret qui porte le mot de passe.
        secret: SecretId,
    },
    /// Revérifie les suppressions et garde de quoi les finir.
    ReleaseAccounts {
        /// Comptes à supprimer.
        accounts: Vec<Removal>,
    },
    /// Après la reconstruction : empreintes retirées, dossiers effacés.
    FinishRemovals {
        /// Comptes supprimés.
        names: Vec<String>,
    },
}

impl UserAction {
    /// Identifiant du secret du mot de passe d'un compte à créer.
    pub fn password_secret_id(name: &str) -> Result<SecretId, String> {
        SecretId::new(format!("account:{name}"))
    }

    /// JSON de l'action, pour `Contribution::actions` et `PanelPlan::actions`.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

/// Handler du panneau, enregistré dans le registre.
#[derive(Debug, Default, Clone, Copy)]
pub struct UsersHandler;

fn valid_new_name(name: &str) -> Result<(), String> {
    if !is_account_name(name) {
        Err("invalid account name".to_owned())
    } else if is_reserved(name) {
        Err(format!("reserved account name: {name}"))
    } else {
        Ok(())
    }
}

fn distinct<'a>(names: impl Iterator<Item = &'a String>) -> Result<Vec<String>, String> {
    let names: Vec<String> = names.cloned().collect();
    let set: BTreeSet<&String> = names.iter().collect();
    if names.is_empty() || names.len() > MAX_ACCOUNTS || set.len() != names.len() {
        return Err("invalid account list".to_owned());
    }
    for name in &names {
        valid_new_name(name)?;
    }
    Ok(names)
}

impl PrivilegedHandler for UsersHandler {
    fn panel_id(&self) -> &'static str {
        DESCRIPTOR.id
    }

    fn parse(
        &self,
        action: &serde_json::Value,
        secrets: &SecretStore,
    ) -> Result<Box<dyn PrivilegedAction>, Refusal> {
        let refuse = |reason: String| Refusal::new(DESCRIPTOR.id, reason);
        let parsed: UserAction = serde_json::from_value(action.clone())
            .map_err(|e| refuse(format!("unknown or malformed action: {e}")))?;
        match parsed {
            UserAction::PrepareAccount { name, secret } => {
                valid_new_name(&name).map_err(refuse)?;
                // Le secret d'un compte porte son nom : pas de mot de passe
                // d'un autre compte détourné vers celui-ci.
                if Some(&secret) != UserAction::password_secret_id(&name).ok().as_ref() {
                    return Err(refuse("the secret does not belong to this account".into()));
                }
                let password = secrets
                    .get(&secret)
                    .map(|s| SecretString::from(s.expose_secret().to_owned()))
                    .ok_or_else(|| refuse(format!("missing secret {secret}")))?;
                if password_problem(password.expose_secret()).is_some() {
                    // Jamais la valeur lue dans le message.
                    return Err(refuse(format!("password refused for {name}")));
                }
                Ok(Box::new(Prepare { name, password }))
            }
            UserAction::ReleaseAccounts { accounts } => {
                distinct(accounts.iter().map(|a| &a.name)).map_err(refuse)?;
                Ok(Box::new(Release { accounts }))
            }
            UserAction::FinishRemovals { names } => {
                let names = distinct(names.iter()).map_err(refuse)?;
                Ok(Box::new(Finish { names }))
            }
        }
    }
}

// ----------------------------------------------------------------------------
// Lecture de /etc/passwd et /etc/group
// ----------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Passwd {
    name: String,
    uid: u32,
    gid: u32,
    home: String,
    shell: String,
}

fn read_text(sys: &dyn RootSystem, path: &str) -> Result<String, ActionError> {
    let bytes = sys
        .read_file(Path::new(path))?
        .ok_or_else(|| ActionError::Other(format!("{path} is missing")))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn passwd(sys: &dyn RootSystem) -> Result<Vec<Passwd>, ActionError> {
    Ok(read_text(sys, "/etc/passwd")?
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(':').collect();
            let [name, _, uid, gid, _, home, shell] = f.as_slice() else {
                return None;
            };
            Some(Passwd {
                name: (*name).to_owned(),
                uid: uid.parse().ok()?,
                gid: gid.parse().ok()?,
                home: (*home).to_owned(),
                shell: (*shell).to_owned(),
            })
        })
        .collect())
}

fn is_human(entry: &Passwd) -> bool {
    let shell = entry.shell.rsplit('/').next().unwrap_or("");
    (UID_MIN..=UID_MAX).contains(&entry.uid)
        && !shell.is_empty()
        && shell != "nologin"
        && shell != "false"
}

/// Membres humains de `wheel` (groupe principal ou supplémentaire).
fn admins(sys: &dyn RootSystem, users: &[Passwd]) -> Result<BTreeSet<String>, ActionError> {
    let group = read_text(sys, "/etc/group")?;
    let wheel = group.lines().find_map(|line| {
        let f: Vec<&str> = line.split(':').collect();
        let [name, _, gid, members] = f.as_slice() else {
            return None;
        };
        (*name == ADMIN_GROUP).then(|| {
            (
                gid.parse::<u32>().ok(),
                members
                    .split(',')
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            )
        })
    });
    let Some((gid, members)) = wheel else {
        return Ok(BTreeSet::new());
    };
    Ok(users
        .iter()
        .filter(|u| Some(u.gid) == gid)
        .map(|u| u.name.clone())
        .chain(members)
        .filter(|name| users.iter().any(|u| &u.name == name && is_human(u)))
        .collect())
}

/// UID de la session qui a lancé le helper (`/proc/self/loginuid` survit à
/// `pkexec`), s'il est lisible.
fn caller_uid(sys: &dyn RootSystem) -> Option<u32> {
    let text = sys.read_file(Path::new("/proc/self/loginuid")).ok()??;
    let uid: u32 = String::from_utf8_lossy(&text).trim().parse().ok()?;
    // 4294967295 : pas de session de connexion.
    (uid != u32::MAX).then_some(uid)
}

fn removal_marker(name: &str) -> PathBuf {
    Path::new(HASH_DIR).join(format!("{name}.removal"))
}

fn command_error(program: &str, status: Option<i32>) -> ActionError {
    ActionError::Command {
        program: PathBuf::from(program),
        status: status.map_or_else(|| "signal".into(), |s| s.to_string()),
        // Pas de stderr brut : il pourrait citer l'entrée.
        stderr: "see the helper log".to_owned(),
    }
}

fn is_yescrypt(hash: &str) -> bool {
    hash.starts_with("$y$")
        && hash.len() <= HASH_MAX
        && hash
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"./$".contains(&b))
}

// ----------------------------------------------------------------------------
// Empreinte d'un compte à créer
// ----------------------------------------------------------------------------

struct Prepare {
    name: String,
    password: SecretString,
}

impl PrivilegedAction for Prepare {
    fn describe(&self) -> String {
        format!("Prepare the password of the new account {}", self.name)
    }

    fn phase(&self) -> Phase {
        Phase::BeforeRebuild
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        log.log(&self.describe());
        if passwd(sys)?.iter().any(|u| u.name == self.name) {
            return Err(ActionError::Refused(format!(
                "the account {} already exists",
                self.name
            )));
        }
        if sys.dry_run() {
            log.log(&format!("dry run: no hash written for {}", self.name));
            return Ok(());
        }
        sys.create_dir_all(Path::new(HASH_DIR), 0o700)?;
        // Le mot de passe passe par l'entrée standard de mkpasswd.
        let mut stdin = self.password.expose_secret().as_bytes().to_vec();
        stdin.push(b'\n');
        let out = sys.run(
            Path::new(MKPASSWD),
            &[
                OsString::from("-m"),
                OsString::from("yescrypt"),
                OsString::from("--stdin"),
            ],
            Some(&stdin),
        )?;
        if !out.success() {
            return Err(command_error(MKPASSWD, out.status));
        }
        let hash = String::from_utf8_lossy(&out.stdout);
        let hash = hash.trim_end_matches('\n');
        if !is_yescrypt(hash) {
            return Err(ActionError::Other("mkpasswd: unexpected hash".to_owned()));
        }
        // `write_file` remplace un lien symbolique au lieu de le suivre.
        sys.write_file(
            Path::new(&hash_path(&self.name)),
            format!("{hash}\n").as_bytes(),
            0o600,
            None,
        )?;
        log.log(&format!("password prepared for {}", self.name));
        Ok(())
    }
}

// ----------------------------------------------------------------------------
// Suppression : avant la reconstruction
// ----------------------------------------------------------------------------

struct Release {
    accounts: Vec<Removal>,
}

impl PrivilegedAction for Release {
    fn describe(&self) -> String {
        format!("Check the deletion of {} account(s)", self.accounts.len())
    }

    fn phase(&self) -> Phase {
        Phase::BeforeRebuild
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        log.log(&self.describe());
        let refuse = |why: String| ActionError::Refused(why);
        let users = passwd(sys)?;
        // Échec fermé : sans appelant connu, aucune garde ne peut s'appliquer.
        let caller = caller_uid(sys).ok_or_else(|| refuse("caller unknown".into()))?;
        let removed: BTreeSet<&str> = self.accounts.iter().map(|a| a.name.as_str()).collect();
        let mut targets = Vec::new();
        for account in &self.accounts {
            let entry = users
                .iter()
                .find(|u| u.name == account.name)
                .ok_or_else(|| refuse(format!("{}: not in /etc/passwd", account.name)))?;
            if !is_human(entry) || entry.uid == 65534 {
                return Err(refuse(format!("{}: not a login account", account.name)));
            }
            if entry.uid == caller {
                return Err(refuse(format!(
                    "{}: the account of the caller cannot be deleted",
                    account.name
                )));
            }
            if entry.home != format!("{HOME_ROOT}/{}", account.name) {
                return Err(refuse(format!(
                    "{}: unexpected personal folder",
                    account.name
                )));
            }
            // Un compte créé par le Control Center a une empreinte.
            if sys
                .read_file(Path::new(&hash_path(&account.name)))?
                .is_none()
            {
                return Err(refuse(format!(
                    "{}: not an account created by the Control Center",
                    account.name
                )));
            }
            targets.push((account, entry.uid));
        }
        let admins = admins(sys, &users)?;
        if admins.iter().any(|a| removed.contains(a.as_str()))
            && admins.iter().all(|a| removed.contains(a.as_str()))
        {
            return Err(refuse(
                "the last administrator cannot be deleted".to_owned(),
            ));
        }
        if sys.dry_run() {
            log.log("dry run: nothing recorded");
            return Ok(());
        }
        sys.create_dir_all(Path::new(HASH_DIR), 0o700)?;
        for (account, uid) in targets {
            let marker = format!("uid={uid}\nhome={}\n", u8::from(account.delete_home));
            sys.write_file(
                &removal_marker(&account.name),
                marker.as_bytes(),
                0o600,
                None,
            )?;
        }
        Ok(())
    }
}

// ----------------------------------------------------------------------------
// Suppression : après la reconstruction
// ----------------------------------------------------------------------------

struct Finish {
    names: Vec<String>,
}

struct Marker {
    uid: u32,
    delete_home: bool,
}

fn parse_marker(text: &str) -> Option<Marker> {
    let mut uid = None;
    let mut home = None;
    for line in text.lines() {
        match line.split_once('=')? {
            ("uid", v) => uid = v.parse().ok(),
            ("home", "1") => home = Some(true),
            ("home", "0") => home = Some(false),
            _ => return None,
        }
    }
    let uid: u32 = uid?;
    (UID_MIN..=UID_MAX).contains(&uid).then_some(Marker {
        uid,
        delete_home: home?,
    })
}

/// Vrai si un processus de cet UID réel existe encore.
fn has_processes(sys: &dyn RootSystem, uid: u32) -> Result<bool, ActionError> {
    let out = sys.run(
        Path::new(PGREP),
        &[OsString::from("-U"), OsString::from(uid.to_string())],
        None,
    )?;
    Ok(out.success())
}

fn wait_for_none(sys: &dyn RootSystem, uid: u32, polls: u32) -> Result<bool, ActionError> {
    for _ in 0..polls {
        if !has_processes(sys, uid)? {
            return Ok(true);
        }
        std::thread::sleep(STOP_POLL);
    }
    Ok(!has_processes(sys, uid)?)
}

fn signal(sys: &dyn RootSystem, name: &str, uid: u32) -> Result<(), ActionError> {
    // Seuls les processus de l'UID **réel** du compte supprimé (`-U`).
    sys.run(
        Path::new(PKILL),
        &[
            OsString::from(format!("-{name}")),
            OsString::from("-U"),
            OsString::from(uid.to_string()),
        ],
        None,
    )
    .map(drop)
}

/// Arrête les processus restants du compte supprimé : logind (échec ignoré),
/// SIGTERM, attente bornée, SIGKILL aux survivants.
fn stop_processes(sys: &dyn RootSystem, uid: u32, caller: Option<u32>) -> Result<(), String> {
    // Échec fermé : appelant inconnu, aucun processus n'est arrêté.
    let Some(caller) = caller else {
        return Err("caller unknown".into());
    };
    if !(UID_MIN..=UID_MAX).contains(&uid) || uid == 65534 || uid == caller {
        return Err("refusing to stop the processes of this UID".to_owned());
    }
    let fail = |e: ActionError| e.to_string();
    let _ = sys.run(
        Path::new(LOGINCTL),
        &[
            OsString::from("terminate-user"),
            OsString::from(uid.to_string()),
        ],
        None,
    );
    if !has_processes(sys, uid).map_err(fail)? {
        return Ok(());
    }
    signal(sys, "TERM", uid).map_err(fail)?;
    if !wait_for_none(sys, uid, STOP_POLLS).map_err(fail)? {
        signal(sys, "KILL", uid).map_err(fail)?;
        if !wait_for_none(sys, uid, STOP_POLLS / 2).map_err(fail)? {
            return Err("processes of the deleted account are still running".to_owned());
        }
    }
    Ok(())
}

/// Libère puis efface `/home/<compte>` seulement si toutes les gardes tiennent.
/// Une garde qui ne tient pas garde le dossier : l'erreur dit pourquoi.
fn delete_home(
    sys: &dyn RootSystem,
    log: &mut dyn EventSink,
    name: &str,
    marker: &Marker,
    caller: Option<u32>,
) -> Result<(), String> {
    let home = PathBuf::from(HOME_ROOT).join(name);
    let mountinfo =
        |sys: &dyn RootSystem| read_text(sys, "/proc/self/mountinfo").map_err(|e| e.to_string());
    stop_processes(sys, marker.uid, caller)?;
    log.log(&format!("processes of the deleted account {name} stopped"));
    // Montages de session, du plus profond au moins profond ; au premier
    // échec, rien n'est effacé.
    for mount in session_mounts_under(&home, &mountinfo(sys)?) {
        let out = sys
            .run(Path::new(UMOUNT), &[mount.clone().into_os_string()], None)
            .map_err(|e| e.to_string())?;
        if !out.success() {
            return Err(format!("umount {} failed", mount.display()));
        }
        log.log(&format!("unmounted: {}", mount.display()));
    }
    if let Some(mount) = mounts_under(&home, &mountinfo(sys)?).first() {
        return Err(format!("{}: mount point", mount.display()));
    }
    // `stat` ne suit pas les liens : « directory <uid> » exactement.
    let out = sys
        .run(
            Path::new(STAT),
            &[
                OsString::from("-c"),
                OsString::from("%F %u"),
                OsString::from("--"),
                home.clone().into_os_string(),
            ],
            None,
        )
        .map_err(|e| e.to_string())?;
    let described = String::from_utf8_lossy(&out.stdout);
    if !out.success() || described.trim() != format!("directory {}", marker.uid) {
        return Err(format!(
            "{}: not a folder owned by the deleted account",
            home.display()
        ));
    }
    let out = sys
        .run(
            Path::new(RM),
            &[
                OsString::from("-rf"),
                OsString::from("--one-file-system"),
                OsString::from("--preserve-root"),
                OsString::from("--"),
                home.clone().into_os_string(),
            ],
            None,
        )
        .map_err(|e| e.to_string())?;
    if !out.success() {
        return Err(format!("{}: deletion failed", home.display()));
    }
    log.log(&format!("personal folder deleted: {}", home.display()));
    Ok(())
}

impl PrivilegedAction for Finish {
    fn describe(&self) -> String {
        format!("Finish the deletion of {} account(s)", self.names.len())
    }

    fn phase(&self) -> Phase {
        Phase::AfterRebuild
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        log.log(&self.describe());
        if sys.dry_run() {
            log.log("dry run: nothing removed");
            return Ok(());
        }
        let users = passwd(sys)?;
        let caller = caller_uid(sys);
        for name in &self.names {
            // Pas de marqueur : la suppression n'a pas été préparée (ou déjà
            // terminée) : rien à faire, idempotent.
            let marker_path = removal_marker(name);
            let Some(bytes) = sys.read_file(&marker_path)? else {
                log.log(&format!("{name}: no deletion prepared"));
                continue;
            };
            let Some(marker) = parse_marker(&String::from_utf8_lossy(&bytes)) else {
                log.log(&format!("{name}: unreadable deletion record, folder kept"));
                sys.remove_file(&marker_path)?;
                continue;
            };
            sys.remove_file(Path::new(&hash_path(name)))?;
            if marker.delete_home {
                if users.iter().any(|u| &u.name == name) {
                    log.log(&format!(
                        "personal folder kept: {name} exists until the next restart"
                    ));
                } else if let Err(reason) = delete_home(sys, log, name, &marker, caller) {
                    log.log(&format!("personal folder kept: {reason}"));
                }
            }
            sys.remove_file(&marker_path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::type_complexity)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use glfos_panel_api::{CommandOutput, Secret, VecEventSink};

    use super::*;

    const PASSWORD: &str = "SENTINEL-DO-NOT-LEAK-7f3a";
    // Empreinte factice, de la forme yescrypt.
    const FAKE_HASH: &str = "$y$j9T$fakefakefake$fakefakefakefakefakefakefakefakefake";
    const PASSWD: &str = "root:x:0:0::/root:/bin/bash\n\
        glfuser:x:1000:100::/home/glfuser:/bin/bash\n\
        alice:x:1001:100::/home/alice:/bin/bash\n\
        bob:x:1002:100::/home/bob:/bin/bash\n\
        sshd:x:993:993::/var/empty:/bin/nologin\n\
        nobody:x:65534:65534::/var/empty:/bin/nologin\n\
        svc:x:1500:100::/home/svc:/bin/nologin\n";
    const GROUP: &str = "root:x:0:\nwheel:x:1:glfuser,alice\nusers:x:100:\n";

    type Responder = Box<dyn Fn(&Path, &[OsString]) -> CommandOutput>;

    struct FakeRoot {
        files: RefCell<BTreeMap<PathBuf, (Vec<u8>, u32)>>,
        commands: RefCell<Vec<(PathBuf, Vec<String>, Option<Vec<u8>>)>>,
        respond: Responder,
        dry: bool,
    }

    fn ok() -> CommandOutput {
        CommandOutput {
            status: Some(0),
            ..CommandOutput::default()
        }
    }

    fn failed() -> CommandOutput {
        CommandOutput {
            status: Some(1),
            ..CommandOutput::default()
        }
    }

    impl FakeRoot {
        fn new(passwd: &str) -> Self {
            let root = FakeRoot {
                files: RefCell::default(),
                commands: RefCell::default(),
                respond: Box::new(|_, _| ok()),
                dry: false,
            };
            root.put("/etc/passwd", passwd);
            root.put("/etc/group", GROUP);
            root
        }
        fn put(&self, path: &str, content: &str) {
            self.files
                .borrow_mut()
                .insert(path.into(), (content.as_bytes().to_vec(), 0o644));
        }
        fn has(&self, path: &str) -> bool {
            self.files.borrow().contains_key(Path::new(path))
        }
        fn ran(&self, program: &str) -> Vec<Vec<String>> {
            self.commands
                .borrow()
                .iter()
                .filter(|(p, _, _)| p == Path::new(program))
                .map(|(_, args, _)| args.clone())
                .collect()
        }
    }

    impl RootSystem for FakeRoot {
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
        let mut store = SecretStore::default();
        store.insert(Secret::new(
            SecretId::new(id).unwrap(),
            SecretString::from(value.to_owned()),
        ));
        store
    }

    fn parse(
        value: serde_json::Value,
        secrets: &SecretStore,
    ) -> Result<Box<dyn PrivilegedAction>, Refusal> {
        UsersHandler.parse(&value, secrets)
    }

    fn prepare(name: &str) -> serde_json::Value {
        serde_json::json!({"type": "prepare_account", "name": name, "secret": format!("account:{name}")})
    }

    fn release(accounts: &[(&str, bool)]) -> serde_json::Value {
        serde_json::json!({"type": "release_accounts", "accounts": accounts.iter().map(|(n, h)| serde_json::json!({"name": n, "delete_home": h})).collect::<Vec<_>>()})
    }

    fn finish(names: &[&str]) -> serde_json::Value {
        serde_json::json!({"type": "finish_removals", "names": names})
    }

    fn run(action: &dyn PrivilegedAction, root: &FakeRoot) -> (Result<(), ActionError>, String) {
        let mut log = VecEventSink::default();
        let result = action.run(root, &mut log);
        (result, format!("{:?}", log.events))
    }

    fn hashing(root: &mut FakeRoot) {
        root.respond = Box::new(|program, _| {
            if program == Path::new(MKPASSWD) {
                CommandOutput {
                    status: Some(0),
                    stdout: format!("{FAKE_HASH}\n").into_bytes(),
                    ..CommandOutput::default()
                }
            } else {
                ok()
            }
        });
    }

    #[test]
    fn the_password_is_hashed_in_root_through_stdin_only() {
        let mut root = FakeRoot::new(PASSWD);
        hashing(&mut root);
        let action = parse(prepare("dave"), &store("account:dave", PASSWORD)).unwrap();
        assert_eq!(action.phase(), Phase::BeforeRebuild);
        assert!(!action.describe().contains(PASSWORD));
        let (result, log) = run(action.as_ref(), &root);
        result.unwrap();
        let commands = root.commands.borrow();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].1, ["-m", "yescrypt", "--stdin"]);
        assert_eq!(
            commands[0].2.as_deref(),
            Some(format!("{PASSWORD}\n").as_bytes())
        );
        let files = root.files.borrow();
        let (content, mode) = files
            .get(Path::new("/var/lib/glf-customizer/accounts/dave.hash"))
            .unwrap();
        assert_eq!(*mode, 0o600);
        assert_eq!(content, format!("{FAKE_HASH}\n").as_bytes());
        assert!(!log.contains(PASSWORD));
        assert!(commands[0].1.iter().all(|a| !a.contains(PASSWORD)));
    }

    #[test]
    fn a_failing_or_odd_mkpasswd_is_an_error_that_does_not_quote_the_password() {
        let mut root = FakeRoot::new(PASSWD);
        root.respond = Box::new(|_, _| failed());
        let action = parse(prepare("dave"), &store("account:dave", PASSWORD)).unwrap();
        let err = run(action.as_ref(), &root).0.unwrap_err();
        assert!(!err.to_string().contains(PASSWORD));
        assert!(!root.has("/var/lib/glf-customizer/accounts/dave.hash"));
        root.respond = Box::new(|_, _| CommandOutput {
            status: Some(0),
            stdout: b"plain text\n".to_vec(),
            ..CommandOutput::default()
        });
        assert!(run(action.as_ref(), &root).0.is_err());
        assert!(!root.has("/var/lib/glf-customizer/accounts/dave.hash"));
    }

    #[test]
    fn an_existing_account_is_not_prepared_and_dry_run_writes_nothing() {
        let mut root = FakeRoot::new(PASSWD);
        hashing(&mut root);
        let action = parse(prepare("bob"), &store("account:bob", PASSWORD)).unwrap();
        assert!(run(action.as_ref(), &root).0.is_err());
        let action = parse(prepare("dave"), &store("account:dave", PASSWORD)).unwrap();
        root.dry = true;
        run(action.as_ref(), &root).0.unwrap();
        assert!(root.commands.borrow().is_empty());
        assert!(!root.has("/var/lib/glf-customizer/accounts/dave.hash"));
    }

    #[test]
    fn hostile_or_malformed_actions_are_refused_without_quoting_the_input() {
        let secrets = store("account:dave", PASSWORD);
        let bad_prepare = |name: &str| serde_json::json!({"type": "prepare_account", "name": name, "secret": format!("account:{name}")});
        for name in [
            "root",
            "nixbld1",
            "systemd-network",
            "nobody",
            "wheel",
            "Root",
            "",
            "../etc",
            "a/b",
            "a b",
            "a;b",
            "a\nb",
            "$(id)",
            "-rf",
            "1abc",
            &"a".repeat(33),
            "é",
        ] {
            let secrets = if SecretId::new(format!("account:{name}")).is_ok() {
                store(&format!("account:{name}"), PASSWORD)
            } else {
                SecretStore::default()
            };
            assert!(parse(bad_prepare(name), &secrets).is_err(), "{name:?}");
            assert!(
                parse(release(&[(name, false)]), &secrets).is_err(),
                "{name:?}"
            );
            assert!(parse(finish(&[name]), &secrets).is_err(), "{name:?}");
        }
        for value in [
            serde_json::json!({"type": "prepare_account", "name": "dave", "secret": "account:bob"}),
            serde_json::json!({"type": "prepare_account", "name": "dave", "secret": "account:dave", "extra": 1}),
            serde_json::json!({"type": "prepare_account", "name": "dave", "secret": "missing"}),
            serde_json::json!({"type": "prepare_account", "name": "dave"}),
            serde_json::json!({"type": "release_accounts", "accounts": []}),
            serde_json::json!({"type": "release_accounts", "accounts": [{"name": "bob"}]}),
            serde_json::json!({"type": "release_accounts", "accounts": [{"name": "bob", "delete_home": true, "x": 1}]}),
            release(&[("bob", true), ("bob", false)]),
            finish(&[]),
            serde_json::json!({"type": "format_disk"}),
            serde_json::json!("remove"),
        ] {
            assert!(parse(value.clone(), &secrets).is_err(), "{value}");
        }
        let many: Vec<String> = (0..65).map(|i| format!("u{i}")).collect();
        assert!(parse(
            finish(&many.iter().map(String::as_str).collect::<Vec<_>>()),
            &secrets
        )
        .is_err());
        // Mot de passe trop court, avec saut de ligne, vide : jamais cité.
        for bad in ["short", "12345678\n", "1234\u{0}5678", ""] {
            let err = parse(prepare("dave"), &store("account:dave", bad))
                .err()
                .unwrap();
            assert!(!err.to_string().contains(bad) || bad.is_empty());
        }
    }

    #[test]
    fn actions_round_trip_through_json() {
        let action = UserAction::PrepareAccount {
            name: "dave".into(),
            secret: UserAction::password_secret_id("dave").unwrap(),
        };
        let back: UserAction = serde_json::from_value(action.to_value()).unwrap();
        assert_eq!(back, action);
    }

    fn managed(root: &FakeRoot, names: &[&str]) {
        for name in names {
            root.put(
                &format!("/var/lib/glf-customizer/accounts/{name}.hash"),
                "h\n",
            );
        }
    }

    #[test]
    fn deletion_refuses_system_caller_unmanaged_and_odd_accounts() {
        let root = FakeRoot::new(PASSWD);
        managed(
            &root,
            &["alice", "bob", "svc", "sshd", "nobody", "root", "glfuser"],
        );
        root.put("/proc/self/loginuid", "1000\n");
        for name in ["root", "sshd", "nobody", "svc", "glfuser", "ghost"] {
            let action = parse(release(&[(name, true)]), &SecretStore::default());
            let Ok(action) = action else { continue };
            assert!(run(action.as_ref(), &root).0.is_err(), "{name}");
        }
        assert!(!root.has("/var/lib/glf-customizer/accounts/bob.removal"));
        // Compte hors du Control Center : pas d'empreinte.
        let root2 = FakeRoot::new(PASSWD);
        let action = parse(release(&[("bob", true)]), &SecretStore::default()).unwrap();
        assert!(run(action.as_ref(), &root2).0.is_err());
        // Home inattendu.
        let root3 = FakeRoot::new(&PASSWD.replace("/home/bob", "/srv/bob"));
        managed(&root3, &["bob"]);
        assert!(run(action.as_ref(), &root3).0.is_err());
    }

    #[test]
    fn the_last_administrator_is_never_deleted() {
        let root = FakeRoot::new(PASSWD);
        root.put("/proc/self/loginuid", "1000\n");
        managed(&root, &["alice", "glfuser"]);
        // alice et glfuser sont les deux administrateurs : les supprimer tous les deux est refusé.
        let both = parse(
            release(&[("alice", false), ("glfuser", false)]),
            &SecretStore::default(),
        )
        .unwrap();
        assert!(run(both.as_ref(), &root).0.is_err());
        // alice seule : glfuser reste.
        let one = parse(release(&[("alice", false)]), &SecretStore::default()).unwrap();
        run(one.as_ref(), &root).0.unwrap();
        let (marker, mode) = root
            .files
            .borrow()
            .get(Path::new("/var/lib/glf-customizer/accounts/alice.removal"))
            .cloned()
            .unwrap();
        assert_eq!(
            (String::from_utf8(marker).unwrap().as_str(), mode),
            ("uid=1001\nhome=0\n", 0o600)
        );
    }

    /// Réponses d'un système où `/home/bob` est un vrai dossier de l'UID 1002.
    fn home_system(root: &mut FakeRoot, stat: &'static str, pgrep_alive: bool) {
        root.respond = Box::new(move |program, _| match program.to_str().unwrap_or("") {
            STAT => CommandOutput {
                status: Some(0),
                stdout: stat.as_bytes().to_vec(),
                ..CommandOutput::default()
            },
            PGREP if !pgrep_alive => failed(),
            _ => ok(),
        });
    }

    fn after_rebuild() -> FakeRoot {
        // Le compte `bob` n'existe plus.
        let root = FakeRoot::new(&PASSWD.replace("bob:x:1002:100::/home/bob:/bin/bash\n", ""));
        root.put("/var/lib/glf-customizer/accounts/bob.hash", "h\n");
        root.put(
            "/var/lib/glf-customizer/accounts/bob.removal",
            "uid=1002\nhome=1\n",
        );
        root.put("/proc/self/loginuid", "1000\n");
        root.put(
            "/proc/self/mountinfo",
            "25 1 0:22 / / rw - ext4 /dev/sda1 rw\n",
        );
        root
    }

    #[test]
    fn the_folder_is_deleted_only_when_every_guard_holds() {
        let mut root = after_rebuild();
        home_system(&mut root, "directory 1002\n", false);
        let action = parse(finish(&["bob"]), &SecretStore::default()).unwrap();
        assert_eq!(action.phase(), Phase::AfterRebuild);
        let (result, log) = run(action.as_ref(), &root);
        result.unwrap();
        assert!(log.contains("personal folder deleted"));
        assert_eq!(
            root.ran(RM),
            [[
                "-rf",
                "--one-file-system",
                "--preserve-root",
                "--",
                "/home/bob"
            ]]
        );
        assert!(!root.has("/var/lib/glf-customizer/accounts/bob.hash"));
        assert!(!root.has("/var/lib/glf-customizer/accounts/bob.removal"));
        // Seuls les processus de l'UID réel du compte supprimé sont visés.
        for args in root.ran(PKILL).into_iter().chain(root.ran(PGREP)) {
            assert!(
                args.contains(&"-U".to_owned()) && args.contains(&"1002".to_owned()),
                "{args:?}"
            );
        }
    }

    #[test]
    fn a_folder_that_is_a_symlink_or_belongs_to_someone_else_is_kept() {
        for stat in [
            "symbolic link 1002\n",
            "directory 0\n",
            "directory 1001\n",
            "regular file 1002\n",
            "",
        ] {
            let mut root = after_rebuild();
            home_system(&mut root, stat, false);
            let action = parse(finish(&["bob"]), &SecretStore::default()).unwrap();
            let (result, log) = run(action.as_ref(), &root);
            result.unwrap();
            assert!(root.ran(RM).is_empty(), "{stat:?}");
            assert!(log.contains("personal folder kept"), "{stat:?}");
            assert!(!root.has("/var/lib/glf-customizer/accounts/bob.hash"));
        }
    }

    #[test]
    fn a_mounted_folder_is_kept_and_session_mounts_are_unmounted_deepest_first() {
        let mut root = after_rebuild();
        home_system(&mut root, "directory 1002\n", false);
        root.put(
            "/proc/self/mountinfo",
            "36 25 0:30 / /home/bob/.gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
             37 25 0:31 / /home/bob/.gvfs/x rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
             38 25 0:32 / /home/bob/data rw - ext4 /dev/sdb1 rw\n",
        );
        let action = parse(finish(&["bob"]), &SecretStore::default()).unwrap();
        run(action.as_ref(), &root).0.unwrap();
        assert_eq!(
            root.ran(UMOUNT),
            [["/home/bob/.gvfs/x"], ["/home/bob/.gvfs"]]
        );
        // Le disque monté sous le dossier empêche l'effacement.
        assert!(root.ran(RM).is_empty());
    }

    #[test]
    fn nothing_is_deleted_while_the_account_still_exists_or_a_process_survives() {
        // Compte encore présent (reconstruction `boot`).
        let mut root = FakeRoot::new(PASSWD);
        root.put(
            "/var/lib/glf-customizer/accounts/bob.removal",
            "uid=1002\nhome=1\n",
        );
        root.put("/var/lib/glf-customizer/accounts/bob.hash", "h\n");
        home_system(&mut root, "directory 1002\n", false);
        let action = parse(finish(&["bob"]), &SecretStore::default()).unwrap();
        run(action.as_ref(), &root).0.unwrap();
        assert!(root.ran(RM).is_empty() && root.ran(PKILL).is_empty());
        // Un processus survit à SIGKILL : dossier gardé.
        let mut root = after_rebuild();
        home_system(&mut root, "directory 1002\n", true);
        let (result, log) = run(action.as_ref(), &root);
        result.unwrap();
        assert!(root.ran(RM).is_empty());
        assert!(log.contains("personal folder kept"));
        assert_eq!(root.ran(PKILL).len(), 2, "TERM then KILL");
    }

    #[test]
    fn a_tampered_record_never_targets_a_system_uid_or_another_folder() {
        for marker in [
            "uid=0\nhome=1\n",
            "uid=65534\nhome=1\n",
            "uid=1002\nhome=1\nx=1\n",
            "uid=abc\nhome=1\n",
            "home=1\n",
            "garbage",
        ] {
            let mut root = after_rebuild();
            root.put("/var/lib/glf-customizer/accounts/bob.removal", marker);
            home_system(&mut root, "directory 1002\n", false);
            let action = parse(finish(&["bob"]), &SecretStore::default()).unwrap();
            run(action.as_ref(), &root).0.unwrap();
            assert!(
                root.ran(RM).is_empty() && root.ran(PKILL).is_empty(),
                "{marker:?}"
            );
        }
    }

    #[test]
    fn finishing_is_idempotent() {
        let mut root = after_rebuild();
        home_system(&mut root, "directory 1002\n", false);
        let action = parse(finish(&["bob"]), &SecretStore::default()).unwrap();
        run(action.as_ref(), &root).0.unwrap();
        let before = root.commands.borrow().len();
        run(action.as_ref(), &root).0.unwrap();
        assert_eq!(root.commands.borrow().len(), before);
    }

    #[test]
    fn an_unreadable_loginuid_fails_closed() {
        // Release : refus.
        for loginuid in [None, Some("4294967295\n"), Some("garbage\n")] {
            let root = FakeRoot::new(PASSWD);
            root.put("/var/lib/glf-customizer/accounts/bob.hash", "h\n");
            if let Some(text) = loginuid {
                root.put("/proc/self/loginuid", text);
            }
            let action = parse(release(&[("bob", true)]), &SecretStore::default()).unwrap();
            let (result, _) = run(action.as_ref(), &root);
            match result {
                Err(ActionError::Refused(why)) => assert!(why.contains("caller unknown")),
                other => panic!("attendu Refused, obtenu {other:?}"),
            }
        }
        // FinishRemovals : le dossier est gardé, rien n'est tué ni effacé.
        let mut root = after_rebuild();
        root.files
            .borrow_mut()
            .remove(Path::new("/proc/self/loginuid"));
        home_system(&mut root, "directory 1002\n", false);
        let action = parse(finish(&["bob"]), &SecretStore::default()).unwrap();
        let (result, log) = run(action.as_ref(), &root);
        result.unwrap();
        assert!(log.contains("personal folder kept"));
        assert!(root.ran(PKILL).is_empty() && root.ran(RM).is_empty());
    }

    #[test]
    fn the_caller_is_never_stopped() {
        let mut root = after_rebuild();
        root.put("/proc/self/loginuid", "1002\n");
        home_system(&mut root, "directory 1002\n", false);
        let action = parse(finish(&["bob"]), &SecretStore::default()).unwrap();
        run(action.as_ref(), &root).0.unwrap();
        assert!(root.ran(PKILL).is_empty() && root.ran(RM).is_empty());
    }
}
