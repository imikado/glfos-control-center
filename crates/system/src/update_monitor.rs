//! Détection d'une mise à jour glf-update en cours (port [`UpdateMonitor`],
//! spec §5.9), **sans droits et sans jamais prendre le verrou de glf-update**.
//!
//! | Source | Ce qu'elle dit |
//! |---|---|
//! | `/proc/locks` + inode de `/run/lock/glf-update.lock` | un glf-update **tient son verrou** (source qui fait foi) |
//! | systemd (D-Bus) : `glfos-update.service` | mise à jour automatique en cours (`ActiveState`) et depuis quand (`ExecMainStartTimestamp`) |
//! | systemd (D-Bus) : `glfos-update.timer` | prochaine mise à jour automatique (`NextElapseUSecRealtime`) |
//! | `/var/lib/glfos/last-rebuild-status` | résultat de la dernière mise à jour (`ok\|date\|raison\|notification`) |
//! | `/var/log/glfos-update.log` | progression (dernières lignes) |
//!
//! Tous ces noms sont regroupés dans [`GlfUpdateNames`], seule structure à
//! modifier si glf-os les change (test de conformité dans la machine
//! virtuelle, §8.2).
//!
//! Pourquoi ne jamais prendre le verrou : même un essai `flock --nonblock` de
//! quelques millisecondes ferait échouer avec le code `75` un glf-update qui
//! démarre au même instant (§5.9). Ce module ne fait qu'un `stat` du fichier
//! de verrou et une lecture de `/proc/locks` ; il n'ouvre jamais le fichier de
//! verrou.
//!
//! **Bloquant** : à appeler hors du thread GTK (§7).

use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use glfos_core::contract::{LastRebuild, PortError, RunningUpdate, UpdateMonitor, UpdateStatus};
use glfos_core::SystemPaths;

use crate::dbus::{DbusClient, DbusError};
use crate::fs::io_error;

/// Noms et chemins de glf-update 1.5.0 utilisés par le Control Center
/// (§5.9). **Seul endroit** où ils sont écrits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlfUpdateNames {
    /// Service de la mise à jour automatique.
    pub service: String,
    /// Minuteur de la mise à jour automatique.
    pub timer: String,
    /// Fichier de verrou (`flock`) de glf-update.
    pub lock: PathBuf,
    /// Fichier d'état de la dernière mise à jour.
    pub status: PathBuf,
    /// Journal de glf-update.
    pub log: PathBuf,
    /// Table des verrous du noyau (jamais déplacée sous la racine du bac à sable).
    pub proc_locks: PathBuf,
}

/// Unité systemd de la mise à jour automatique (glf-update 1.5.0).
pub const GLF_UPDATE_SERVICE: &str = "glfos-update.service";
/// Minuteur de la mise à jour automatique (glf-update 1.5.0).
pub const GLF_UPDATE_TIMER: &str = "glfos-update.timer";

impl GlfUpdateNames {
    /// Noms de glf-update 1.5.0, chemins pris dans `paths` (bac à sable compris).
    pub fn from_paths(paths: &SystemPaths) -> Self {
        GlfUpdateNames {
            service: GLF_UPDATE_SERVICE.to_owned(),
            timer: GLF_UPDATE_TIMER.to_owned(),
            lock: paths.glf_update_lock.clone(),
            status: paths.glf_update_status.clone(),
            log: paths.glf_update_log.clone(),
            proc_locks: paths.proc_locks.clone(),
        }
    }
}

/// État d'un service systemd.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServiceState {
    /// `ActiveState` (`active`, `activating`, `inactive`, `failed`…).
    pub active_state: String,
    /// `ExecMainStartTimestamp`, si connu.
    pub started: Option<SystemTime>,
}

impl ServiceState {
    /// Vrai si le service tourne (`activating` ou `active`).
    pub fn is_running(&self) -> bool {
        matches!(
            self.active_state.as_str(),
            "active" | "activating" | "reloading"
        )
    }
}

/// Lecture de l'état des unités systemd (remplaçable dans les tests).
pub trait SystemdUnits: Send + Sync {
    /// État d'un service ; `inactive` s'il n'est pas chargé.
    fn service_state(&self, unit: &str) -> Result<ServiceState, DbusError>;
    /// Prochaine échéance d'un minuteur ; `None` s'il n'y en a pas.
    fn timer_next(&self, unit: &str) -> Result<Option<SystemTime>, DbusError>;
}

const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

/// Microsecondes systemd (temps réel) → instant ; `0` et `u64::MAX` : aucun.
fn from_usec(usec: u64) -> Option<SystemTime> {
    (usec != 0 && usec != u64::MAX).then(|| UNIX_EPOCH + Duration::from_micros(usec))
}

/// systemd par D-Bus système (lecture seule, sans droits). La connexion est
/// ouverte au premier appel puis réutilisée.
#[derive(Default)]
pub struct SystemdDbus {
    client: Mutex<Option<DbusClient>>,
}

impl SystemdDbus {
    /// Client paresseux.
    pub fn new() -> Self {
        SystemdDbus::default()
    }

    fn client(&self) -> Result<DbusClient, DbusError> {
        let mut guard = self
            .client
            .lock()
            .map_err(|_| DbusError::Failed("poisoned D-Bus client".into()))?;
        if let Some(client) = guard.as_ref() {
            return Ok(client.clone());
        }
        let client = DbusClient::system()?;
        *guard = Some(client.clone());
        Ok(client)
    }

    /// Chemin de l'objet d'une unité chargée ; `None` si elle n'est pas chargée.
    fn unit_path(&self, client: &DbusClient, unit: &str) -> Result<Option<String>, DbusError> {
        let reply: Result<zbus::zvariant::OwnedObjectPath, _> =
            client.call(SYSTEMD, SYSTEMD_PATH, MANAGER, "GetUnit", &(unit,));
        match reply {
            Ok(path) => Ok(Some(path.as_str().to_owned())),
            Err(DbusError::Unknown(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

impl SystemdUnits for SystemdDbus {
    fn service_state(&self, unit: &str) -> Result<ServiceState, DbusError> {
        let client = self.client()?;
        let Some(path) = self.unit_path(&client, unit)? else {
            return Ok(ServiceState {
                active_state: "inactive".into(),
                started: None,
            });
        };
        let active_state: String = client.get_property(
            SYSTEMD,
            &path,
            "org.freedesktop.systemd1.Unit",
            "ActiveState",
        )?;
        let started: u64 = client.get_property(
            SYSTEMD,
            &path,
            "org.freedesktop.systemd1.Service",
            "ExecMainStartTimestamp",
        )?;
        Ok(ServiceState {
            active_state,
            started: from_usec(started),
        })
    }

    fn timer_next(&self, unit: &str) -> Result<Option<SystemTime>, DbusError> {
        let client = self.client()?;
        let Some(path) = self.unit_path(&client, unit)? else {
            return Ok(None);
        };
        let next: u64 = client.get_property(
            SYSTEMD,
            &path,
            "org.freedesktop.systemd1.Timer",
            "NextElapseUSecRealtime",
        )?;
        Ok(from_usec(next))
    }
}

/// Identité d'un fichier dans `/proc/locks` : périphérique et inode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileId {
    /// Majeur du périphérique.
    pub major: u32,
    /// Mineur du périphérique.
    pub minor: u32,
    /// Inode.
    pub inode: u64,
}

impl FileId {
    /// Identité de `path` (`stat`, sans ouvrir le fichier) ; `None` s'il n'existe pas.
    pub fn of(path: &Path) -> Result<Option<FileId>, PortError> {
        match std::fs::metadata(path) {
            Ok(meta) => Ok(Some(FileId {
                major: rustix::fs::major(meta.dev()),
                minor: rustix::fs::minor(meta.dev()),
                inode: meta.ino(),
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io_error(path, e)),
        }
    }
}

/// Vrai si `/proc/locks` (contenu `table`) montre un verrou **tenu** sur
/// `file`. Les lignes `->` (processus en attente du verrou) ne comptent pas.
///
/// Format d'une ligne : `1: FLOCK  ADVISORY  WRITE 1234 00:1a:5678 0 EOF`
/// (périphérique en hexadécimal `majeur:mineur`, inode en décimal).
pub fn lock_held_in(table: &str, file: FileId) -> bool {
    table.lines().any(|line| {
        let mut fields = line.split_whitespace();
        let _id = fields.next();
        let Some(kind) = fields.next() else {
            return false;
        };
        if kind == "->" {
            return false;
        }
        // kind, mode (ADVISORY/MANDATORY), accès (READ/WRITE), pid, dev:ino
        let Some(location) = fields.nth(3) else {
            return false;
        };
        let mut parts = location.split(':');
        let (Some(major), Some(minor), Some(inode), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return false;
        };
        u32::from_str_radix(major, 16) == Ok(file.major)
            && u32::from_str_radix(minor, 16) == Ok(file.minor)
            && inode.parse::<u64>() == Ok(file.inode)
    })
}

/// Interprète le fichier d'état `last-rebuild-status` de glf-update
/// (`ok|…`, `failed|date|raison|notification`, `running|…`).
pub fn parse_last_rebuild(content: &str) -> Option<LastRebuild> {
    let line = content.lines().next()?.trim();
    if line.is_empty() {
        return None;
    }
    Some(match line.split('|').next() {
        Some("ok") => LastRebuild::Success,
        Some("failed") => LastRebuild::Failure(line.to_owned()),
        _ => LastRebuild::Unknown(line.to_owned()),
    })
}

/// Taille lue à la fin du journal pour en extraire les dernières lignes.
const LOG_TAIL_BYTES: u64 = 16 * 1024;

/// Dernières lignes non vides d'un fichier (au plus `count`) ; vide s'il est
/// absent ou illisible (la progression est facultative, §5.9).
pub fn tail_lines(path: &Path, count: usize) -> Vec<String> {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return Vec::new();
    };
    let start = len.saturating_sub(LOG_TAIL_BYTES);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    if file.take(LOG_TAIL_BYTES).read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = text.lines().collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0); // première ligne probablement coupée
    }
    let lines: Vec<String> = lines
        .into_iter()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .map(str::to_owned)
        .collect();
    lines[lines.len().saturating_sub(count)..].to_vec()
}

/// Implémentation de [`UpdateMonitor`] pour glf-update 1.5.0.
pub struct GlfUpdateMonitor {
    names: GlfUpdateNames,
    systemd: Arc<dyn SystemdUnits>,
    progress_lines: usize,
}

impl std::fmt::Debug for GlfUpdateMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlfUpdateMonitor")
            .field("names", &self.names)
            .finish_non_exhaustive()
    }
}

impl GlfUpdateMonitor {
    /// Moniteur du système (`paths`), systemd lu par D-Bus système.
    pub fn new(paths: &SystemPaths) -> Self {
        GlfUpdateMonitor::with_systemd(
            GlfUpdateNames::from_paths(paths),
            Arc::new(SystemdDbus::new()),
        )
    }

    /// Moniteur avec ses noms et sa source systemd (tests).
    pub fn with_systemd(names: GlfUpdateNames, systemd: Arc<dyn SystemdUnits>) -> Self {
        GlfUpdateMonitor {
            names,
            systemd,
            progress_lines: 5,
        }
    }

    /// Nombre de lignes de journal renvoyées dans [`RunningUpdate::progress`].
    pub fn progress_lines(mut self, count: usize) -> Self {
        self.progress_lines = count;
        self
    }

    /// Noms utilisés.
    pub fn names(&self) -> &GlfUpdateNames {
        &self.names
    }

    fn read_proc_locks(&self) -> Result<String, PortError> {
        std::fs::read_to_string(&self.names.proc_locks)
            .map_err(|e| io_error(&self.names.proc_locks, e))
    }

    fn last_result(&self) -> Option<LastRebuild> {
        std::fs::read_to_string(&self.names.status)
            .ok()
            .and_then(|c| parse_last_rebuild(&c))
    }
}

impl UpdateMonitor for GlfUpdateMonitor {
    /// `stat` du fichier de verrou, puis recherche de son inode dans
    /// `/proc/locks`. Fichier de verrou absent : aucun glf-update n'a tourné
    /// depuis le démarrage, donc pas de verrou.
    fn lock_held(&self) -> Result<bool, PortError> {
        let Some(file) = FileId::of(&self.names.lock)? else {
            return Ok(false);
        };
        Ok(lock_held_in(&self.read_proc_locks()?, file))
    }

    /// État complet. Seule l'erreur de lecture du verrou est remontée ;
    /// systemd injoignable ou fichiers d'état absents donnent des champs vides.
    fn status(&self) -> Result<UpdateStatus, PortError> {
        let held = self.lock_held()?;
        let service = match self.systemd.service_state(&self.names.service) {
            Ok(state) => Some(state),
            Err(e) => {
                tracing::debug!("systemd: {} unreadable: {e}", self.names.service);
                None
            }
        };
        let next_automatic = self
            .systemd
            .timer_next(&self.names.timer)
            .unwrap_or_else(|e| {
                tracing::debug!("systemd: {} unreadable: {e}", self.names.timer);
                None
            });
        let running = held.then(|| {
            let automatic = service.as_ref().is_some_and(ServiceState::is_running);
            // glf-update ouvre (`exec 9>`) son fichier de verrou en démarrant :
            // sa date de modification donne le début d'un lancement manuel.
            let since = if automatic {
                service.as_ref().and_then(|s| s.started)
            } else {
                None
            }
            .or_else(|| {
                std::fs::metadata(&self.names.lock)
                    .and_then(|m| m.modified())
                    .ok()
            });
            RunningUpdate {
                automatic,
                since,
                progress: tail_lines(&self.names.log, self.progress_lines),
            }
        });
        Ok(UpdateStatus {
            running,
            next_automatic,
            last_result: self.last_result(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::fs::FlockOperation;

    struct FakeSystemd {
        state: Result<ServiceState, DbusError>,
        next: Option<SystemTime>,
    }

    impl SystemdUnits for FakeSystemd {
        fn service_state(&self, unit: &str) -> Result<ServiceState, DbusError> {
            assert_eq!(unit, GLF_UPDATE_SERVICE);
            self.state.clone()
        }
        fn timer_next(&self, unit: &str) -> Result<Option<SystemTime>, DbusError> {
            assert_eq!(unit, GLF_UPDATE_TIMER);
            Ok(self.next)
        }
    }

    fn monitor(root: &Path, systemd: FakeSystemd) -> GlfUpdateMonitor {
        let paths = SystemPaths::under_root(root);
        crate::paths::prepare_sandbox(&paths).unwrap();
        GlfUpdateMonitor::with_systemd(GlfUpdateNames::from_paths(&paths), Arc::new(systemd))
    }

    fn idle() -> FakeSystemd {
        FakeSystemd {
            state: Ok(ServiceState {
                active_state: "inactive".into(),
                started: None,
            }),
            next: None,
        }
    }

    #[test]
    fn names_of_glf_update_1_5_0() {
        let names = GlfUpdateNames::from_paths(&SystemPaths::system());
        assert_eq!(names.service, "glfos-update.service");
        assert_eq!(names.timer, "glfos-update.timer");
        assert_eq!(names.lock, Path::new("/run/lock/glf-update.lock"));
        assert_eq!(
            names.status,
            Path::new("/var/lib/glfos/last-rebuild-status")
        );
        assert_eq!(names.log, Path::new("/var/log/glfos-update.log"));
        assert_eq!(names.proc_locks, Path::new("/proc/locks"));
    }

    #[test]
    fn proc_locks_lines_are_parsed() {
        let file = FileId {
            major: 0,
            minor: 0x1a,
            inode: 5678,
        };
        let table = "1: POSIX  ADVISORY  WRITE 99 08:01:5678 0 EOF\n\
                     2: FLOCK  ADVISORY  WRITE 1234 00:1a:5678 0 EOF\n";
        assert!(lock_held_in(table, file));
        // Même inode sur un autre périphérique : non.
        assert!(!lock_held_in(
            "1: FLOCK  ADVISORY  WRITE 1 00:1b:5678 0 EOF\n",
            file
        ));
        // Processus en attente du verrou : non.
        assert!(!lock_held_in(
            "2: -> FLOCK  ADVISORY  WRITE 1 00:1a:5678 0 EOF\n",
            file
        ));
        assert!(!lock_held_in("garbage\n\n3: FLOCK\n", file));
        // Grands numéros de périphérique (hexadécimal sur plus de 2 chiffres).
        let big = FileId {
            major: 259,
            minor: 0x10003,
            inode: 7,
        };
        assert!(lock_held_in(
            "4: OFDLCK ADVISORY READ -1 103:10003:7 0 EOF\n",
            big
        ));
    }

    /// Verrou réel posé par le test (`flock`), détecté **sans** le prendre ;
    /// relâché, il est vu libre (§5.9, §8.2).
    #[test]
    fn real_flock_is_detected_without_taking_it() {
        let tmp = tempfile::tempdir().unwrap();
        let monitor = monitor(tmp.path(), idle());
        let lock_path = monitor.names().lock.clone();

        // Pas encore de fichier de verrou : libre.
        assert!(!monitor.lock_held().unwrap());

        let holder = std::fs::File::create(&lock_path).unwrap();
        assert!(!monitor.lock_held().unwrap());

        rustix::fs::flock(&holder, FlockOperation::NonBlockingLockExclusive).unwrap();
        assert!(monitor.lock_held().unwrap());
        let status = monitor.status().unwrap();
        let running = status.running.expect("mise à jour vue en cours");
        assert!(!running.automatic);
        assert!(running.since.is_some());

        // La détection n'a pas pris le verrou : un autre descripteur ne peut
        // toujours pas l'obtenir, et le détenteur le garde.
        let other = std::fs::File::open(&lock_path).unwrap();
        assert!(rustix::fs::flock(&other, FlockOperation::NonBlockingLockShared).is_err());

        rustix::fs::flock(&holder, FlockOperation::Unlock).unwrap();
        assert!(!monitor.lock_held().unwrap());
        assert!(monitor.status().unwrap().running.is_none());
        // Libre, un autre peut maintenant le prendre.
        rustix::fs::flock(&other, FlockOperation::NonBlockingLockShared).unwrap();
    }

    #[test]
    fn lock_held_by_another_process() {
        // `flock(1)` de util-linux, si présent dans l'environnement de test.
        let Some(flock) = std::env::var_os("PATH").and_then(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join("flock"))
                .find(|p| crate::command::is_executable(p))
        }) else {
            eprintln!("flock(1) absent : test sauté");
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let monitor = monitor(tmp.path(), idle());
        let lock = monitor.names().lock.clone();
        let ready = tmp.path().join("ready");
        use std::os::unix::process::CommandExt;
        let mut child = std::process::Command::new(flock)
            .process_group(0)
            .arg(&lock)
            .args(["sh", "-c"])
            .arg(format!("touch {}; sleep 30", ready.display()))
            .spawn()
            .unwrap();
        let start = std::time::Instant::now();
        while !ready.exists() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let held = monitor.lock_held().unwrap();
        // `sleep` hérite du verrou : tout le groupe est tué.
        let pid = rustix::process::Pid::from_child(&child);
        rustix::process::kill_process_group(pid, rustix::process::Signal::KILL).unwrap();
        child.wait().unwrap();
        assert!(held);
        // Le noyau libère le verrou à la fin du dernier détenteur (petit-fils).
        let start = std::time::Instant::now();
        while monitor.lock_held().unwrap() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!monitor.lock_held().unwrap());
    }

    #[test]
    fn automatic_update_and_state_files() {
        let tmp = tempfile::tempdir().unwrap();
        let started = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let next = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let monitor = monitor(
            tmp.path(),
            FakeSystemd {
                state: Ok(ServiceState {
                    active_state: "activating".into(),
                    started: Some(started),
                }),
                next: Some(next),
            },
        )
        .progress_lines(2);
        let names = monitor.names().clone();
        std::fs::write(
            &names.status,
            "failed|2026-01-01T00:00:00+00:00|rebuild|pending\n",
        )
        .unwrap();
        std::fs::write(&names.log, "one\ntwo\n\nthree\r\n").unwrap();
        let holder = std::fs::File::create(&names.lock).unwrap();
        rustix::fs::flock(&holder, FlockOperation::NonBlockingLockExclusive).unwrap();

        let status = monitor.status().unwrap();
        assert_eq!(
            status.running,
            Some(RunningUpdate {
                automatic: true,
                since: Some(started),
                progress: vec!["two".into(), "three".into()],
            })
        );
        assert_eq!(status.next_automatic, Some(next));
        assert!(matches!(status.last_result, Some(LastRebuild::Failure(_))));
    }

    #[test]
    fn systemd_unreachable_is_not_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let monitor = monitor(
            tmp.path(),
            FakeSystemd {
                state: Err(DbusError::Unavailable("no bus".into())),
                next: None,
            },
        );
        let status = monitor.status().unwrap();
        assert_eq!(status, UpdateStatus::default());
    }

    #[test]
    fn unreadable_proc_locks_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let mut names = GlfUpdateNames::from_paths(&SystemPaths::under_root(tmp.path()));
        names.proc_locks = tmp.path().join("no-proc-locks");
        std::fs::create_dir_all(names.lock.parent().unwrap()).unwrap();
        std::fs::write(&names.lock, b"").unwrap();
        let monitor = GlfUpdateMonitor::with_systemd(names, Arc::new(idle()));
        assert!(monitor.lock_held().is_err());
        assert!(monitor.status().is_err());
    }

    #[test]
    fn last_rebuild_status_formats() {
        assert_eq!(
            parse_last_rebuild("ok|2026-01-01T00:00:00+00:00||none\n"),
            Some(LastRebuild::Success)
        );
        assert!(matches!(
            parse_last_rebuild("running|x|update-interrupted|pending"),
            Some(LastRebuild::Unknown(_))
        ));
        assert_eq!(parse_last_rebuild(""), None);
    }

    #[test]
    fn usec_conversion() {
        assert_eq!(from_usec(0), None);
        assert_eq!(from_usec(u64::MAX), None);
        assert_eq!(
            from_usec(1_000_000),
            Some(UNIX_EPOCH + Duration::from_secs(1))
        );
    }

    #[test]
    fn tail_of_a_long_log() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("log");
        let content: String = (0..5000).map(|i| format!("line {i}\n")).collect();
        std::fs::write(&log, content).unwrap();
        assert_eq!(tail_lines(&log, 2), ["line 4998", "line 4999"]);
        assert!(tail_lines(&tmp.path().join("missing"), 3).is_empty());
    }

    /// Lecture réelle de systemd sur ce poste, si le bus est là (lecture
    /// seule, sans droits) ; sautée sinon.
    #[test]
    fn real_systemd_is_readable_if_available() {
        let systemd = SystemdDbus::new();
        match systemd.service_state("glfos-cc-does-not-exist.service") {
            Ok(state) => assert!(!state.is_running()),
            Err(e) => eprintln!("systemd injoignable ({e}) : test sauté"),
        }
    }
}
