//! Détection d'un glf-update en cours par le helper (§5.9) : moniteur
//! `/proc/locks` de `glfos_system`, avec un `/proc/locks` écrit par le
//! test (déterministe). TEST-02.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::MetadataExt;
use std::path::Path;

use glfos_core::contract::UpdateMonitor;
use glfos_core::SystemPaths;
use glfos_system::update_monitor::GlfUpdateMonitor;

struct Setup {
    _tmp: tempfile::TempDir,
    monitor: GlfUpdateMonitor,
    lock: std::path::PathBuf,
    proc_locks: std::path::PathBuf,
    major: u32,
    minor: u32,
    inode: u64,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let lock = tmp.path().join("glf-update.lock");
    std::fs::write(&lock, "").unwrap();
    let meta = std::fs::metadata(&lock).unwrap();
    let proc_locks = tmp.path().join("locks");
    let mut paths = SystemPaths::under_root(tmp.path());
    paths.glf_update_lock = lock.clone();
    paths.proc_locks = proc_locks.clone();
    Setup {
        monitor: GlfUpdateMonitor::new(&paths),
        lock,
        proc_locks,
        major: rustix::fs::major(meta.dev()),
        minor: rustix::fs::minor(meta.dev()),
        inode: meta.ino(),
        _tmp: tmp,
    }
}

fn write_locks(path: &Path, content: &str) {
    std::fs::write(path, content).unwrap();
}

#[test]
fn flock_on_the_lock_file_is_detected() {
    let s = setup();
    write_locks(
        &s.proc_locks,
        &format!(
            "1: FLOCK  ADVISORY  WRITE 4242 {:02x}:{:02x}:{} 0 EOF\n",
            s.major, s.minor, s.inode
        ),
    );
    assert!(s.monitor.lock_held().unwrap());
    assert!(s.monitor.status().unwrap().running.is_some());
}

#[test]
fn no_lock_and_missing_lock_file() {
    let s = setup();
    write_locks(
        &s.proc_locks,
        &format!(
            "1: POSIX  ADVISORY  WRITE 1 {:02x}:{:02x}:{} 0 EOF\n",
            s.major,
            s.minor,
            s.inode + 1
        ),
    );
    assert!(!s.monitor.lock_held().unwrap());
    std::fs::remove_file(&s.lock).unwrap();
    assert!(!s.monitor.lock_held().unwrap());
}

#[test]
fn blocked_waiters_lines_are_tolerated() {
    let s = setup();
    write_locks(
        &s.proc_locks,
        &format!(
            "1: FLOCK  ADVISORY  WRITE 4242 {0:02x}:{1:02x}:{2} 0 EOF\n1: -> FLOCK  ADVISORY  WRITE 4343 {0:02x}:{1:02x}:{2} 0 EOF\n",
            s.major, s.minor, s.inode
        ),
    );
    assert!(s.monitor.lock_held().unwrap());
}

/// Même numéro d'inode sur un **autre** système de fichiers : ce n'est pas
/// le verrou de glf-update. Le moniteur ne compare que l'inode : le helper
/// attendrait (jusqu'au délai, puis `wait_timeout`) un glf-update qui ne
/// tourne pas.
#[test]
fn same_inode_on_another_device_is_not_the_lock() {
    let s = setup();
    write_locks(
        &s.proc_locks,
        &format!(
            "1: POSIX  ADVISORY  WRITE 4242 {:02x}:{:02x}:{} 0 EOF\n",
            s.major + 1,
            s.minor + 7,
            s.inode
        ),
    );
    assert!(!s.monitor.lock_held().unwrap());
}

#[test]
fn unreadable_proc_locks_is_an_error() {
    let s = setup();
    assert!(s.monitor.lock_held().is_err());
}
