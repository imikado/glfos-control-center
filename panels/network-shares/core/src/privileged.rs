//! Actions root du panneau (§5, §4.3) : comptes Samba et fichiers
//! d'identifiants. Typées et validées ; le helper les exécute sans jamais
//! recevoir de commande ni de chemin libre.
//!
//! - `SetSambaPassword` / `RemoveSambaAccount` : après la reconstruction ;
//! - `WriteCredentialsFile` : immédiate, hors reconstruction.
//!
//! Les mots de passe arrivent par le magasin de secrets (entrée standard du
//! helper) et ne sont jamais dans un fichier temporaire, un argument ou un
//! journal : `smbpasswd -s` les lit sur son entrée standard.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use glfos_panel_api::{
    ActionError, EventSink, Phase, PrivilegedAction, PrivilegedHandler, Refusal, RootSystem,
    SecretId, SecretStore,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};

use crate::credentials::domain::name_problem;
use crate::shared::{SambaUser, CREDENTIALS_DIR, DEDICATED_GROUP, PENDING_PASSWORDS_DIR};
use crate::DESCRIPTOR;

/// `smbpasswd` du paquet `samba`, chemin du store fixé à la compilation
/// (`GLFOS_CC_SMBPASSWD`, §8.1).
pub const SMBPASSWD: &str = match option_env!("GLFOS_CC_SMBPASSWD") {
    Some(path) => path,
    None => "/run/current-system/sw/bin/smbpasswd",
};

fn pdbedit() -> PathBuf {
    Path::new(SMBPASSWD).with_file_name("pdbedit")
}

/// Une action du panneau, telle qu'elle voyage dans le plan (JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SambaAction {
    /// Pose le mot de passe Samba d'un compte dédié (ou le met en attente
    /// si le compte n'existe pas encore : reconstruction `boot`).
    SetSambaPassword {
        /// Compte dédié.
        user: SambaUser,
        /// Identifiant du secret qui porte le mot de passe.
        secret: SecretId,
    },
    /// Supprime l'entrée Samba d'un compte dédié qui ne sert plus.
    RemoveSambaAccount {
        /// Compte dédié.
        user: SambaUser,
    },
    /// Crée un fichier d'identifiants `0600` dans `/etc/samba/credentials/`.
    WriteCredentialsFile {
        /// Nom du fichier (sans dossier).
        name: String,
        /// Nom d'utilisateur.
        username: String,
        /// Domaine (vide : aucun).
        domain: String,
        /// Identifiant du secret qui porte le mot de passe.
        secret: SecretId,
    },
}

impl SambaAction {
    /// Identifiant du secret du mot de passe d'un compte.
    pub fn password_secret_id(user: &SambaUser) -> Result<SecretId, String> {
        SecretId::new(format!("samba:{}", user.as_str()))
    }

    /// Identifiant du secret d'un fichier d'identifiants (un seul par plan).
    pub fn credentials_secret_id() -> SecretId {
        // Invariant : `credentials-password` respecte la forme d'un identifiant.
        SecretId::new("credentials-password").unwrap_or_else(|_| unreachable_id())
    }

    /// JSON de l'action, pour `Contribution::actions` et `PanelPlan::actions`.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

#[allow(clippy::expect_used)]
fn unreachable_id() -> SecretId {
    // Invariant prouvé par le test `fixed_secret_id_is_valid`.
    SecretId::new("credentials").expect("static secret id")
}

/// Handler du panneau, enregistré dans le registre.
#[derive(Debug, Default, Clone, Copy)]
pub struct NetworkSharesHandler;

fn no_control(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

/// Longueur maximale d'un mot de passe, en octets (comme le panneau Utilisateurs).
pub const PASSWORD_MAX: usize = 256;

/// Un mot de passe acceptable : non vide, aucun caractère de contrôle (NUL,
/// saut de ligne : `smbpasswd` et `mount.cifs` lisent des chaînes C ou des
/// lignes), 256 octets au plus (BUG-QA-03-007).
fn password_ok(text: &str) -> bool {
    !text.is_empty() && no_control(text) && text.len() <= PASSWORD_MAX
}

impl PrivilegedHandler for NetworkSharesHandler {
    fn panel_id(&self) -> &'static str {
        DESCRIPTOR.id
    }

    fn parse(
        &self,
        action: &serde_json::Value,
        secrets: &SecretStore,
    ) -> Result<Box<dyn PrivilegedAction>, Refusal> {
        let refuse = |reason: String| Refusal::new(DESCRIPTOR.id, reason);
        let parsed: SambaAction = serde_json::from_value(action.clone())
            .map_err(|e| refuse(format!("unknown or malformed action: {e}")))?;
        let password = |id: &SecretId| {
            secrets
                .get(id)
                .map(|s| SecretString::from(s.expose_secret().to_owned()))
                .ok_or_else(|| refuse(format!("missing secret {id}")))
        };
        match parsed {
            SambaAction::SetSambaPassword { user, secret } => {
                // Le secret porte le nom du compte : pas de mot de passe d'un
                // autre compte détourné vers celui-ci (comme Utilisateurs).
                if SambaAction::password_secret_id(&user).as_ref() != Ok(&secret) {
                    return Err(refuse("the secret does not belong to this account".into()));
                }
                let password = password(&secret)?;
                if !password_ok(password.expose_secret()) {
                    return Err(refuse("invalid password".to_owned()));
                }
                Ok(Box::new(SetPassword { user, password }))
            }
            SambaAction::RemoveSambaAccount { user } => Ok(Box::new(RemoveAccount { user })),
            SambaAction::WriteCredentialsFile {
                name,
                username,
                domain,
                secret,
            } => {
                if let Some(problem) = name_problem(&name) {
                    return Err(refuse(problem.to_owned()));
                }
                if username.is_empty() || !no_control(&username) || !no_control(&domain) {
                    return Err(refuse("invalid user name or domain".to_owned()));
                }
                if secret != SambaAction::credentials_secret_id() {
                    return Err(refuse("the secret does not belong to this file".into()));
                }
                let password = password(&secret)?;
                if !password_ok(password.expose_secret()) {
                    return Err(refuse("invalid password".to_owned()));
                }
                Ok(Box::new(WriteCredentials {
                    name,
                    username,
                    domain,
                    password,
                }))
            }
        }
    }
}

/// Refuse un compte existant qui n'est pas un compte dédié du panneau
/// (BUG-TEST-12-001) : `root`, comptes de connexion (uid >= 1000) et, quand le
/// groupe dédié existe, tout compte qui n'en fait pas partie. Un compte absent
/// est accepté (créé à la reconstruction).
fn ensure_dedicated(sys: &dyn RootSystem, user: &SambaUser) -> Result<(), ActionError> {
    let refuse = |why: &str| {
        ActionError::Other(format!(
            "{} is not a dedicated Samba account: {why}",
            user.as_str()
        ))
    };
    let passwd = sys.read_file(Path::new("/etc/passwd"))?.unwrap_or_default();
    let passwd = String::from_utf8_lossy(&passwd);
    let prefix = format!("{}:", user.as_str());
    let Some(line) = passwd.lines().find(|l| l.starts_with(&prefix)) else {
        return Ok(());
    };
    let fields: Vec<&str> = line.split(':').collect();
    let uid: u32 = fields
        .get(2)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| refuse("unreadable uid"))?;
    let gid: Option<u32> = fields.get(3).and_then(|v| v.parse().ok());
    if uid == 0 || uid >= 1000 {
        return Err(refuse("system or login account"));
    }
    let group = sys.read_file(Path::new("/etc/group"))?.unwrap_or_default();
    let group = String::from_utf8_lossy(&group);
    let dedicated = group.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.first() == Some(&DEDICATED_GROUP)).then(|| {
            let members = f.get(3).copied().unwrap_or("");
            (
                f.get(2).and_then(|g| g.parse::<u32>().ok()),
                members.split(',').any(|m| m == user.as_str()),
            )
        })
    });
    match dedicated {
        Some((g, member)) if !member && g != gid => Err(refuse("not in the dedicated group")),
        Some(_) => Ok(()),
        // Compte existant sans groupe dédié : rien ne prouve qu'il est à nous
        // (BUG-INTEG-00-007).
        None => Err(refuse("the dedicated group does not exist")),
    }
}

struct SetPassword {
    user: SambaUser,
    password: SecretString,
}

impl SetPassword {
    fn pending_path(&self) -> PathBuf {
        Path::new(PENDING_PASSWORDS_DIR).join(self.user.as_str())
    }

    fn stdin(&self) -> Vec<u8> {
        // `smbpasswd -s` lit le nouveau mot de passe deux fois.
        let pw = self.password.expose_secret();
        format!("{pw}\n{pw}\n").into_bytes()
    }

    fn account_exists(&self, sys: &dyn RootSystem) -> Result<bool, ActionError> {
        let passwd = sys.read_file(Path::new("/etc/passwd"))?.unwrap_or_default();
        let prefix = format!("{}:", self.user.as_str());
        Ok(String::from_utf8_lossy(&passwd)
            .lines()
            .any(|line| line.starts_with(&prefix)))
    }
}

impl PrivilegedAction for SetPassword {
    fn describe(&self) -> String {
        format!("Set the Samba password of {}", self.user.as_str())
    }

    fn phase(&self) -> Phase {
        Phase::AfterRebuild
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        ensure_dedicated(sys, &self.user)?;
        log.log(&self.describe());
        if self.account_exists(sys)? {
            let out = sys.run(
                Path::new(SMBPASSWD),
                &[
                    OsString::from("-s"),
                    OsString::from("-a"),
                    OsString::from(self.user.as_str()),
                ],
                Some(&self.stdin()),
            )?;
            if !out.success() {
                return Err(ActionError::Command {
                    program: PathBuf::from(SMBPASSWD),
                    status: out
                        .status
                        .map_or_else(|| "signal".into(), |s| s.to_string()),
                    // Pas de stderr brut : il pourrait citer l'entrée.
                    stderr: format!("unable to set the password of {}", self.user.as_str()),
                });
            }
            sys.remove_file(&self.pending_path())?;
            log.log(&format!("password set for {}", self.user.as_str()));
        } else {
            // Le compte sera créé au démarrage de la nouvelle génération ;
            // `nix-samba-pending-passwords.service` posera alors le mot de passe.
            sys.create_dir_all(Path::new(PENDING_PASSWORDS_DIR), 0o700)?;
            sys.write_file(&self.pending_path(), &self.stdin(), 0o600, None)?;
            log.log(&format!(
                "password of {} will be set at next boot",
                self.user.as_str()
            ));
        }
        Ok(())
    }
}

struct RemoveAccount {
    user: SambaUser,
}

impl PrivilegedAction for RemoveAccount {
    fn describe(&self) -> String {
        format!("Remove the Samba account {}", self.user.as_str())
    }

    fn phase(&self) -> Phase {
        Phase::AfterRebuild
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        ensure_dedicated(sys, &self.user)?;
        log.log(&self.describe());
        // Le compte Unix lui-même disparaît avec la reconstruction (il n'est
        // plus déclaré). Une entrée Samba absente n'est pas une erreur
        // (idempotence).
        let out = sys.run(
            &pdbedit(),
            &[
                OsString::from("-x"),
                OsString::from("-u"),
                OsString::from(self.user.as_str()),
            ],
            None,
        )?;
        if !out.success() {
            log.log(&format!("{}: no Samba entry to remove", self.user.as_str()));
        }
        sys.remove_file(&Path::new(PENDING_PASSWORDS_DIR).join(self.user.as_str()))
    }
}

struct WriteCredentials {
    name: String,
    username: String,
    domain: String,
    password: SecretString,
}

impl PrivilegedAction for WriteCredentials {
    fn describe(&self) -> String {
        format!(
            "Create the credentials file {CREDENTIALS_DIR}/{}",
            self.name
        )
    }

    fn phase(&self) -> Phase {
        Phase::Immediate
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        log.log(&self.describe());
        let dir = Path::new(CREDENTIALS_DIR);
        // Dossier lisible (les noms servent à la liste du panneau), fichiers en 0600.
        sys.create_dir_all(dir, 0o755)?;
        let mut content = format!("username={}\n", self.username);
        if !self.domain.is_empty() {
            content.push_str(&format!("domain={}\n", self.domain));
        }
        content.push_str(&format!("password={}\n", self.password.expose_secret()));
        sys.write_file(&dir.join(&self.name), content.as_bytes(), 0o600, None)
    }
}

#[cfg(test)]
#[allow(clippy::type_complexity)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use glfos_panel_api::{CommandOutput, Secret, VecEventSink};

    use super::*;

    #[derive(Default)]
    struct FakeRoot {
        files: RefCell<BTreeMap<PathBuf, (Vec<u8>, u32)>>,
        commands: RefCell<Vec<(PathBuf, Vec<OsString>, Option<Vec<u8>>)>>,
        fail: bool,
    }

    impl RootSystem for FakeRoot {
        fn dry_run(&self) -> bool {
            false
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
                args.to_vec(),
                stdin.map(<[u8]>::to_vec),
            ));
            Ok(CommandOutput {
                status: Some(i32::from(self.fail)),
                ..CommandOutput::default()
            })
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
        NetworkSharesHandler.parse(&value, secrets)
    }

    fn set_password(user: &str) -> serde_json::Value {
        serde_json::json!({"type": "set_samba_password", "user": user, "secret": format!("samba:{user}")})
    }

    #[test]
    fn fixed_secret_id_is_valid() {
        assert_eq!(
            SambaAction::credentials_secret_id().as_str(),
            "credentials-password"
        );
        let user = SambaUser::new("docshare").unwrap();
        assert_eq!(
            SambaAction::password_secret_id(&user).unwrap().as_str(),
            "samba:docshare"
        );
    }

    #[test]
    fn password_of_an_existing_account_goes_through_stdin() {
        let root = FakeRoot::default();
        root.files.borrow_mut().insert(
            "/etc/passwd".into(),
            (b"root:x:0:0\ndocshare:x:990:990\n".to_vec(), 0o644),
        );
        root.files.borrow_mut().insert(
            "/etc/group".into(),
            (b"nix-samba-share:x:990:docshare\n".to_vec(), 0o644),
        );
        root.files.borrow_mut().insert(
            Path::new(PENDING_PASSWORDS_DIR).join("docshare"),
            (b"old".to_vec(), 0o600),
        );
        let action = parse(set_password("docshare"), &store("samba:docshare", "s3cret")).unwrap();
        assert_eq!(action.phase(), Phase::AfterRebuild);
        assert!(!action.describe().contains("s3cret"));
        let mut log = VecEventSink::default();
        action.run(&root, &mut log).unwrap();
        let commands = root.commands.borrow();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].1, ["-s", "-a", "docshare"]);
        assert_eq!(commands[0].2.as_deref(), Some(&b"s3cret\ns3cret\n"[..]));
        // Pas de mot de passe en attente, ni dans les arguments, ni dans le journal.
        assert!(root
            .files
            .borrow()
            .keys()
            .all(|p| !p.starts_with(PENDING_PASSWORDS_DIR)));
        assert!(!format!("{:?}", log.events).contains("s3cret"));
    }

    #[test]
    fn system_and_login_accounts_are_refused() {
        // Noms reserves : refus des l'analyse.
        for name in ["root", "nobody", "nixbld1", "systemd-network"] {
            assert!(parse(set_password(name), &store(&format!("samba:{name}"), "pw")).is_err());
            assert!(parse(
                serde_json::json!({"type": "remove_samba_account", "user": name}),
                &store("x", "y")
            )
            .is_err());
        }
        // Compte existant de connexion (uid >= 1000) ou hors du groupe dedie : refus a l'execution.
        let root = FakeRoot::default();
        root.files.borrow_mut().insert(
            "/etc/passwd".into(),
            (b"alice:x:1000:100::/home/alice:/bin/sh\nsshd:x:993:993::/:/bin/nologin\ndocs:x:990:990::/:/bin/nologin\n".to_vec(), 0o644),
        );
        root.files.borrow_mut().insert(
            "/etc/group".into(),
            (b"nix-samba-share:x:990:\n".to_vec(), 0o644),
        );
        for name in ["alice", "sshd"] {
            let set = parse(set_password(name), &store(&format!("samba:{name}"), "pw")).unwrap();
            assert!(set.run(&root, &mut VecEventSink::default()).is_err());
            let rm = parse(
                serde_json::json!({"type": "remove_samba_account", "user": name}),
                &store("x", "y"),
            )
            .unwrap();
            assert!(rm.run(&root, &mut VecEventSink::default()).is_err());
        }
        assert!(root.commands.borrow().is_empty());
        let ok = parse(set_password("docs"), &store("samba:docs", "pw")).unwrap();
        ok.run(&root, &mut VecEventSink::default()).unwrap();
        assert_eq!(root.commands.borrow().len(), 1);
    }
    #[test]
    fn password_of_a_future_account_is_kept_for_the_next_boot() {
        let root = FakeRoot::default();
        let action = parse(set_password("jeux"), &store("samba:jeux", "pw")).unwrap();
        action.run(&root, &mut VecEventSink::default()).unwrap();
        assert!(root.commands.borrow().is_empty());
        let files = root.files.borrow();
        let (content, mode) = files
            .get(&Path::new(PENDING_PASSWORDS_DIR).join("jeux"))
            .unwrap();
        assert_eq!((content.as_slice(), *mode), (&b"pw\npw\n"[..], 0o600));
    }

    #[test]
    fn a_failing_smbpasswd_is_an_error_that_does_not_quote_the_password() {
        let root = FakeRoot {
            fail: true,
            ..FakeRoot::default()
        };
        root.files.borrow_mut().insert(
            "/etc/passwd".into(),
            (b"docshare:x:990:990\n".to_vec(), 0o644),
        );
        root.files.borrow_mut().insert(
            "/etc/group".into(),
            (b"nix-samba-share:x:990:docshare\n".to_vec(), 0o644),
        );
        let action = parse(set_password("docshare"), &store("samba:docshare", "s3cret")).unwrap();
        let err = action.run(&root, &mut VecEventSink::default()).unwrap_err();
        assert!(!err.to_string().contains("s3cret"));
    }

    #[test]
    fn removal_is_idempotent() {
        let root = FakeRoot {
            fail: true,
            ..FakeRoot::default()
        };
        let action = parse(
            serde_json::json!({"type": "remove_samba_account", "user": "jeux"}),
            &SecretStore::default(),
        )
        .unwrap();
        action.run(&root, &mut VecEventSink::default()).unwrap();
        action.run(&root, &mut VecEventSink::default()).unwrap();
        assert_eq!(root.commands.borrow()[0].1, ["-x", "-u", "jeux"]);
    }

    #[test]
    fn credentials_file_is_written_0600() {
        let action = parse(
            serde_json::json!({"type": "write_credentials_file", "name": "nas", "username": "alice", "domain": "HOME", "secret": "credentials-password"}),
            &store("credentials-password", "p=ss word"),
        )
        .unwrap();
        assert_eq!(action.phase(), Phase::Immediate);
        let root = FakeRoot::default();
        action.run(&root, &mut VecEventSink::default()).unwrap();
        let files = root.files.borrow();
        let (content, mode) = files.get(Path::new("/etc/samba/credentials/nas")).unwrap();
        assert_eq!(*mode, 0o600);
        assert_eq!(
            String::from_utf8_lossy(content),
            "username=alice\ndomain=HOME\npassword=p=ss word\n"
        );
    }

    #[test]
    fn anything_unknown_or_unsafe_is_refused() {
        let secrets = store("credentials-password", "pw");
        let bad_name = |name: &str| serde_json::json!({"type": "write_credentials_file", "name": name, "username": "a", "domain": "", "secret": "credentials-password"});
        for value in [
            bad_name("../etc/passwd"),
            bad_name("a/b"),
            bad_name(""),
            bad_name("/etc/nixos/x"),
            serde_json::json!({"type": "write_credentials_file", "name": "x", "username": "a\nb", "domain": "", "secret": "credentials-password"}),
            serde_json::json!({"type": "write_credentials_file", "name": "x", "username": "a", "domain": "", "secret": "missing"}),
            serde_json::json!({"type": "set_samba_password", "user": "Root", "secret": "credentials-password"}),
            serde_json::json!({"type": "set_samba_password", "user": "a", "secret": "credentials-password", "extra": 1}),
            serde_json::json!({"type": "remove_samba_account", "user": "../x"}),
            serde_json::json!({"type": "format_disk"}),
            serde_json::json!("remove"),
        ] {
            assert!(parse(value.clone(), &secrets).is_err(), "{value}");
        }
        // Mot de passe avec saut de ligne.
        let multi = store("samba:jeux", "a\nb");
        assert!(parse(set_password("jeux"), &multi).is_err());
    }

    #[test]
    fn actions_round_trip_through_json() {
        let user = SambaUser::new("docshare").unwrap();
        let action = SambaAction::SetSambaPassword {
            user: user.clone(),
            secret: SambaAction::password_secret_id(&user).unwrap(),
        };
        let back: SambaAction = serde_json::from_value(action.to_value()).unwrap();
        assert_eq!(back, action);
    }
}

#[cfg(test)]
mod regressions {
    use super::*;
    use glfos_panel_api::{Secret, VecEventSink};
    use std::cell::RefCell;

    /// Système minimal : `/etc/passwd` fixe, aucun groupe, aucune commande.
    struct Passwd {
        passwd: &'static str,
        ran: RefCell<usize>,
    }

    impl RootSystem for Passwd {
        fn dry_run(&self) -> bool {
            false
        }
        fn read_file(&self, path: &Path) -> Result<Option<Vec<u8>>, ActionError> {
            Ok((path == Path::new("/etc/passwd")).then(|| self.passwd.as_bytes().to_vec()))
        }
        fn write_file(
            &self,
            _: &Path,
            _: &[u8],
            _: u32,
            _: Option<(u32, u32)>,
        ) -> Result<(), ActionError> {
            Ok(())
        }
        fn remove_file(&self, _: &Path) -> Result<(), ActionError> {
            Ok(())
        }
        fn create_dir_all(&self, _: &Path, _: u32) -> Result<(), ActionError> {
            Ok(())
        }
        fn run(
            &self,
            _: &Path,
            _: &[OsString],
            _: Option<&[u8]>,
        ) -> Result<glfos_panel_api::CommandOutput, ActionError> {
            *self.ran.borrow_mut() += 1;
            Ok(glfos_panel_api::CommandOutput {
                status: Some(0),
                ..glfos_panel_api::CommandOutput::default()
            })
        }
        fn resolve(&self, path: &Path) -> PathBuf {
            path.to_path_buf()
        }
    }

    fn secrets(entries: &[(&str, &str)]) -> SecretStore {
        let mut store = SecretStore::default();
        for (id, value) in entries {
            store.insert(Secret::new(
                SecretId::new(*id).unwrap(),
                SecretString::from((*value).to_owned()),
            ));
        }
        store
    }

    /// BUG-INTEG-00-007 : sans groupe dédié, un compte système existant est refusé.
    #[test]
    fn a_system_account_is_refused_when_the_dedicated_group_is_missing() {
        let sys = Passwd {
            passwd: "sshd:x:74:74::/var/empty:/bin/nologin\n",
            ran: RefCell::new(0),
        };
        let set = NetworkSharesHandler
            .parse(
                &serde_json::json!({"type": "set_samba_password", "user": "sshd", "secret": "samba:sshd"}),
                &secrets(&[("samba:sshd", "pw")]),
            )
            .unwrap();
        assert!(set.run(&sys, &mut VecEventSink::default()).is_err());
        let rm = NetworkSharesHandler
            .parse(
                &serde_json::json!({"type": "remove_samba_account", "user": "sshd"}),
                &SecretStore::default(),
            )
            .unwrap();
        assert!(rm.run(&sys, &mut VecEventSink::default()).is_err());
        assert_eq!(*sys.ran.borrow(), 0);
        // Un compte absent de /etc/passwd reste accepté (créé à la reconstruction).
        let future = NetworkSharesHandler
            .parse(
                &serde_json::json!({"type": "set_samba_password", "user": "jeux", "secret": "samba:jeux"}),
                &secrets(&[("samba:jeux", "pw")]),
            )
            .unwrap();
        assert!(future.run(&sys, &mut VecEventSink::default()).is_ok());
    }

    /// BUG-QA-03-007 : secret d'un autre compte, NUL et mot de passe trop long refusés.
    #[test]
    fn secrets_are_bound_and_passwords_are_as_strict_as_in_users() {
        let handler = NetworkSharesHandler;
        let hijack = serde_json::json!({"type": "set_samba_password", "user": "alice", "secret": "samba:bob"});
        assert!(handler
            .parse(&hijack, &secrets(&[("samba:bob", "pw")]))
            .is_err());
        let set = serde_json::json!({"type": "set_samba_password", "user": "docs", "secret": "samba:docs"});
        let creds = serde_json::json!({"type": "write_credentials_file", "name": "nas", "username": "a", "domain": "", "secret": "credentials-password"});
        for bad in ["p\0q", "p\tq", "p\u{7f}q", &"x".repeat(PASSWORD_MAX + 1)] {
            assert!(handler
                .parse(&set, &secrets(&[("samba:docs", bad)]))
                .is_err());
            assert!(handler
                .parse(&creds, &secrets(&[("credentials-password", bad)]))
                .is_err());
        }
        let other = serde_json::json!({"type": "write_credentials_file", "name": "nas", "username": "a", "domain": "", "secret": "samba:docs"});
        assert!(handler
            .parse(&other, &secrets(&[("samba:docs", "pw")]))
            .is_err());
        assert!(handler
            .parse(&set, &secrets(&[("samba:docs", "ok pw")]))
            .is_ok());
    }
}
