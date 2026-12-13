//! Détection d'une mise à jour glf-update en cours (spec §5.9) : vrai `flock`
//! posé par le test, vu dans `/proc/locks` **sans que le moniteur ne prenne
//! jamais le verrou**. Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::fs::File;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use common::{install_fake, sandbox};
use glfos_core::contract::{LastRebuild, UpdateMonitor};
use glfos_core::SystemPaths;
use glfos_system::dbus::DbusError;
use glfos_system::update_monitor::{
    GlfUpdateMonitor, GlfUpdateNames, ServiceState, SystemdUnits, GLF_UPDATE_SERVICE,
    GLF_UPDATE_TIMER,
};
use rustix::fs::FlockOperation;

/// systemd simulé.
struct FakeSystemd {
    state: Result<ServiceState, DbusError>,
    next: Result<Option<SystemTime>, DbusError>,
}

impl SystemdUnits for FakeSystemd {
    fn service_state(&self, unit: &str) -> Result<ServiceState, DbusError> {
        assert_eq!(unit, GLF_UPDATE_SERVICE);
        self.state.clone()
    }
    fn timer_next(&self, unit: &str) -> Result<Option<SystemTime>, DbusError> {
        assert_eq!(unit, GLF_UPDATE_TIMER);
        self.next.clone()
    }
}

fn unreachable_systemd() -> Arc<FakeSystemd> {
    Arc::new(FakeSystemd {
        state: Err(DbusError::Failed("no bus".into())),
        next: Err(DbusError::Failed("no bus".into())),
    })
}

struct Env {
    _tmp: tempfile::TempDir,
    paths: SystemPaths,
}

impl Env {
    fn new() -> Env {
        let tmp = sandbox();
        let paths = SystemPaths::under_root(tmp.path());
        glfos_system::paths::prepare_sandbox(&paths).unwrap();
        std::fs::create_dir_all(paths.glf_update_lock.parent().unwrap()).unwrap();
        Env { _tmp: tmp, paths }
    }

    fn monitor(&self, systemd: Arc<dyn SystemdUnits>) -> GlfUpdateMonitor {
        GlfUpdateMonitor::with_systemd(GlfUpdateNames::from_paths(&self.paths), systemd)
    }

    fn lock_path(&self) -> PathBuf {
        self.paths.glf_update_lock.clone()
    }

    /// Prend le verrou comme glf-update (`exec 9>lock; flock -n 9`).
    fn take_lock(&self) -> File {
        let file = File::create(self.lock_path()).unwrap();
        rustix::fs::flock(&file, FlockOperation::NonBlockingLockExclusive).unwrap();
        file
    }
}

/// Vrai si le verrou peut être pris tout de suite (puis relâché).
fn lock_is_free(path: &std::path::Path) -> bool {
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .unwrap();
    rustix::fs::flock(&file, FlockOperation::NonBlockingLockExclusive).is_ok()
}

#[test]
fn names_are_the_glf_update_1_5_0_ones() {
    let names = GlfUpdateNames::from_paths(&SystemPaths::system());
    assert_eq!(names.service, "glfos-update.service");
    assert_eq!(names.timer, "glfos-update.timer");
    assert_eq!(names.lock, PathBuf::from("/run/lock/glf-update.lock"));
    assert_eq!(
        names.status,
        PathBuf::from("/var/lib/glfos/last-rebuild-status")
    );
    assert_eq!(names.log, PathBuf::from("/var/log/glfos-update.log"));
    assert_eq!(names.proc_locks, PathBuf::from("/proc/locks"));
}

#[test]
fn missing_lock_file_means_no_update() {
    let env = Env::new();
    assert!(!env.monitor(unreachable_systemd()).lock_held().unwrap());
    // Le moniteur ne crée pas le fichier de verrou.
    assert!(!env.lock_path().exists());
}

#[test]
fn lock_held_by_this_process_is_detected_and_release_is_seen() {
    let env = Env::new();
    let monitor = env.monitor(unreachable_systemd());
    let guard = env.take_lock();
    assert!(monitor.lock_held().unwrap());
    drop(guard);
    assert!(eventually_free(&monitor));
    // Fichier présent mais libre : toujours libre.
    assert!(env.lock_path().exists());
    assert!(!monitor.lock_held().unwrap());
}

#[test]
fn explicit_unlock_is_seen_as_free() {
    let env = Env::new();
    let monitor = env.monitor(unreachable_systemd());
    let file = env.take_lock();
    assert!(monitor.lock_held().unwrap());
    rustix::fs::flock(&file, FlockOperation::Unlock).unwrap();
    // Libéré au plus vite (rarement observé encore tenu un instant quand
    // beaucoup de tests lancent des processus en parallèle).
    assert!(eventually_free(&monitor));
}

#[test]
fn lock_held_by_the_fake_glf_update_is_detected_without_taking_it() {
    skip_unless_locks_visible!(true);
    let env = Env::new();
    let bin = env.paths.root.join("bin");
    let fake = install_fake(&bin, "glf-update");
    // Une mise à jour « automatique » (sans --apply-config) qui dure 3 s.
    let mut update = Command::new(&fake)
        .env("GLFOS_CC_ROOT", &env.paths.root)
        .env("FAKE_GLF_UPDATE_SLEEP", "3")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let monitor = env.monitor(unreachable_systemd());
    let start = Instant::now();
    while !monitor.lock_held().unwrap() {
        assert!(start.elapsed() < Duration::from_secs(10), "lock never seen");
        std::thread::sleep(Duration::from_millis(10));
    }
    // Pendant ce temps, une seconde instance du faux glf-update voit le verrou
    // tenu (code 75) : le moniteur ne l'a pas libéré ni pris.
    let second = Command::new(&fake)
        .env("GLFOS_CC_ROOT", &env.paths.root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(second.code(), Some(75));
    let status = monitor.status().unwrap();
    let running = status.running.expect("update running");
    assert!(!running.automatic, "systemd unreachable: manual update");
    assert!(running.since.is_some(), "since from the lock file mtime");
    assert_eq!(update.wait().unwrap().code(), Some(0));
    assert!(!monitor.lock_held().unwrap());
    assert_eq!(
        monitor.status().unwrap().last_result,
        Some(LastRebuild::Success)
    );
}

/// Le moniteur ne prend jamais le verrou, même un instant (§5.9) : pendant
/// qu'il interroge en boucle, des prises non bloquantes du verrou par un
/// autre processus réussissent toujours.
#[test]
fn polling_never_takes_the_lock() {
    let env = Env::new();
    std::fs::write(env.lock_path(), "").unwrap();
    let monitor = Arc::new(env.monitor(unreachable_systemd()));
    let stop = Arc::new(AtomicBool::new(false));
    let poller = {
        let monitor = Arc::clone(&monitor);
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut polls = 0u64;
            while !stop.load(Ordering::Relaxed) {
                monitor.lock_held().unwrap();
                polls += 1;
            }
            polls
        })
    };
    let mut failures = 0;
    for _ in 0..300 {
        let status = Command::new("flock")
            .args(["--nonblock", "--exclusive"])
            .arg(env.lock_path())
            .arg("true")
            .status();
        match status {
            Ok(s) if s.success() => {}
            Ok(_) => failures += 1,
            Err(e) => panic!("flock(1) unavailable: {e}"),
        }
        assert!(lock_is_free(&env.lock_path()));
    }
    stop.store(true, Ordering::Relaxed);
    let polls = poller.join().unwrap();
    assert!(polls > 0);
    assert_eq!(failures, 0, "the monitor took glf-update's lock");
}

#[test]
fn lock_held_by_another_process_with_flock_1() {
    let env = Env::new();
    let mut holder = Command::new("flock")
        .arg(env.lock_path())
        .args(["sleep", "2"])
        .spawn()
        .expect("flock(1)");
    let monitor = env.monitor(unreachable_systemd());
    let start = Instant::now();
    while !monitor.lock_held().unwrap() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    holder.wait().unwrap();
    assert!(!monitor.lock_held().unwrap());
}

#[test]
fn a_lock_on_another_file_is_not_glf_update() {
    let env = Env::new();
    std::fs::write(env.lock_path(), "").unwrap();
    let other = File::create(env.paths.root.join("other.lock")).unwrap();
    rustix::fs::flock(&other, FlockOperation::NonBlockingLockExclusive).unwrap();
    assert!(!env.monitor(unreachable_systemd()).lock_held().unwrap());
}

#[test]
fn unreadable_proc_locks_is_an_error_not_a_free_lock() {
    let env = Env::new();
    let _guard = env.take_lock();
    let mut names = GlfUpdateNames::from_paths(&env.paths);
    names.proc_locks = env.paths.root.join("no-proc-locks");
    let monitor = GlfUpdateMonitor::with_systemd(names, unreachable_systemd());
    assert!(monitor.lock_held().is_err());
    assert!(monitor.status().is_err());
}

#[test]
fn automatic_update_uses_systemd_start_time_and_log_tail() {
    let env = Env::new();
    let started = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let next = UNIX_EPOCH + Duration::from_secs(1_800_043_200);
    let systemd = Arc::new(FakeSystemd {
        state: Ok(ServiceState {
            active_state: "activating".into(),
            started: Some(started),
        }),
        next: Ok(Some(next)),
    });
    std::fs::create_dir_all(env.paths.glf_update_log.parent().unwrap()).unwrap();
    let log: String = (1..=20).map(|i| format!("line {i}\n")).collect();
    std::fs::write(&env.paths.glf_update_log, log).unwrap();
    let _guard = env.take_lock();
    let monitor = env.monitor(systemd).progress_lines(3);
    let status = monitor.status().unwrap();
    let running = status.running.unwrap();
    assert!(running.automatic);
    assert_eq!(running.since, Some(started));
    assert_eq!(running.progress, ["line 18", "line 19", "line 20"]);
    assert_eq!(status.next_automatic, Some(next));
}

#[test]
fn service_active_without_lock_is_not_running() {
    // /proc/locks fait foi : un service actif sans verrou tenu (démarrage ou
    // fin) n'est pas une mise à jour en cours.
    let env = Env::new();
    let systemd = Arc::new(FakeSystemd {
        state: Ok(ServiceState {
            active_state: "active".into(),
            started: None,
        }),
        next: Ok(None),
    });
    let status = env.monitor(systemd).status().unwrap();
    assert!(status.running.is_none());
}

#[test]
fn last_rebuild_status_is_read() {
    let env = Env::new();
    let status_file = &env.paths.glf_update_status;
    std::fs::create_dir_all(status_file.parent().unwrap()).unwrap();
    let monitor = env.monitor(unreachable_systemd());
    assert_eq!(monitor.status().unwrap().last_result, None);
    std::fs::write(
        status_file,
        "failed|2026-12-13T10:00:00+01:00|rebuild|notified\n",
    )
    .unwrap();
    assert!(matches!(
        monitor.status().unwrap().last_result,
        Some(LastRebuild::Failure(_))
    ));
    std::fs::write(status_file, "ok|2026-12-13T10:00:00+01:00||none\n").unwrap();
    assert_eq!(
        monitor.status().unwrap().last_result,
        Some(LastRebuild::Success)
    );
}

/// Un autre test du même processus peut lancer un programme pendant que le
/// verrou est ouvert : entre `fork` et `exec`, l'enfant partage brièvement la
/// description de fichier, donc le verrou. On laisse ce court délai passer.
fn eventually_free(monitor: &GlfUpdateMonitor) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if !monitor.lock_held().unwrap() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}
