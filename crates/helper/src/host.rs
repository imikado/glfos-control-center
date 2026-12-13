//! Opérations système propres au helper (verrous, droits, dossier préparé,
//! programmes externes, journald), hors des ports partagés de `glfos-core`.
//!
//! [`Host`] est un trait pour que la séquence d'application reste testable ;
//! [`SysHost`] est l'implémentation réelle (rustix, sans `unsafe`).

use std::any::Any;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use glfos_core::contract::PortError;
use glfos_panel_api::{CommandOutput, LogStream};
use rustix::fs::{FlockOperation, Mode, OFlags};
use rustix::io::Errno;

use crate::strict_fs::{errno, io_error, open_nofollow, open_parent};

/// Verrou tenu tant que la valeur vit.
pub struct LockGuard(#[allow(dead_code)] Box<dyn Any>);

impl LockGuard {
    /// Verrou factice (tests, `--dry-run`).
    pub fn none() -> Self {
        LockGuard(Box::new(()))
    }
}

impl std::fmt::Debug for LockGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LockGuard")
    }
}

/// Opérations système du helper.
pub trait Host {
    /// UID effectif (propriétaire attendu du dossier préparé).
    fn uid(&self) -> u32;

    /// Verrou exclusif **non bloquant** sur `path` (créé `0644` au besoin) ;
    /// `Ok(None)` s'il est déjà tenu.
    fn try_lock(&self, path: &Path) -> Result<Option<LockGuard>, PortError>;

    /// Droits d'un fichier ou d'un dossier existant, sans suivre de lien.
    fn set_mode(&self, path: &Path, mode: u32) -> Result<(), PortError>;

    /// Propriétaire d'un fichier existant, sans suivre de lien.
    fn set_owner(&self, path: &Path, uid: u32, gid: u32) -> Result<(), PortError>;

    /// Crée un dossier `0700` qui ne doit pas exister.
    fn create_private_dir(&self, path: &Path) -> Result<(), PortError>;

    /// Supprime un dossier vide ; pas d'erreur s'il est absent.
    fn remove_dir(&self, path: &Path) -> Result<(), PortError>;

    /// Supprime une arborescence (sans suivre de lien) ; pas d'erreur si absente.
    fn remove_tree(&self, path: &Path) -> Result<(), PortError>;

    /// Copie l'arborescence `src` dans `dst` (créé), liens copiés tels quels.
    fn copy_tree(&self, src: &Path, dst: &Path) -> Result<(), PortError>;

    /// Lance `program` (chemin absolu) et relaie chaque ligne de sa sortie,
    /// sans délai (reconstruction). Renvoie le code de sortie (`None` : signal).
    fn run_streaming(
        &self,
        program: &Path,
        args: &[OsString],
        on_line: &mut dyn FnMut(LogStream, &str),
    ) -> Result<Option<i32>, PortError>;

    /// Lance `program` avec `stdin` (secrets), sortie capturée, délai maximal.
    fn run_capture(
        &self,
        program: &Path,
        args: &[OsString],
        stdin: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<CommandOutput, PortError>;

    /// Vrai si `path` désigne un fichier exécutable (liens suivis : les
    /// programmes de `/run/current-system/sw/bin` sont des liens vers le store).
    fn is_executable(&self, path: &Path) -> bool;

    /// Cible réelle d'un chemin (`/run/current-system` → `/nix/store/…`).
    fn canonical(&self, path: &Path) -> Option<PathBuf>;

    /// Attend.
    fn sleep(&self, duration: Duration);

    /// Envoie une ligne à journald (`SYSLOG_IDENTIFIER=glfos-control-center`).
    fn journal(&self, priority: u8, message: &str);
}

/// Implémentation réelle.
#[derive(Debug, Clone)]
pub struct SysHost {
    /// Socket de journald (`/run/systemd/journal/socket`, déplacé sous la
    /// racine du bac à sable).
    pub journal_socket: PathBuf,
}

/// Identifiant journald des messages du helper (§5.8).
pub const SYSLOG_IDENTIFIER: &str = "glfos-control-center";

fn open_fd(path: &Path) -> Result<std::os::fd::OwnedFd, PortError> {
    open_nofollow(path, OFlags::RDONLY)?.ok_or_else(|| PortError::Io {
        path: path.to_owned(),
        message: "no such file or directory".into(),
    })
}

fn spawn_error(program: &Path, e: std::io::Error) -> PortError {
    if e.kind() == std::io::ErrorKind::NotFound {
        PortError::Unavailable(program.display().to_string())
    } else {
        io_error(program, e)
    }
}

/// Relaie les lignes de `reader` sur `tx`.
fn forward<R: Read + Send + 'static>(
    reader: R,
    stream: LogStream,
    tx: mpsc::Sender<(LogStream, Vec<u8>)>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut line = Vec::new();
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    while line.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
                        line.pop();
                    }
                    if tx.send((stream, line.clone())).is_err() {
                        break;
                    }
                }
            }
        }
    })
}

impl Host for SysHost {
    fn uid(&self) -> u32 {
        rustix::process::geteuid().as_raw()
    }

    fn try_lock(&self, path: &Path) -> Result<Option<LockGuard>, PortError> {
        let (dir, name) = open_parent(path)?.ok_or_else(|| PortError::Io {
            path: path.to_owned(),
            message: "parent directory does not exist".into(),
        })?;
        let fd = rustix::fs::openat(
            &dir,
            &name,
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o644),
        )
        .map_err(|e| errno(path, e))?;
        match rustix::fs::flock(&fd, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Some(LockGuard(Box::new(fd)))),
            Err(Errno::WOULDBLOCK) => Ok(None),
            Err(e) => Err(errno(path, e)),
        }
    }

    fn set_mode(&self, path: &Path, mode: u32) -> Result<(), PortError> {
        let fd = open_fd(path)?;
        rustix::fs::fchmod(&fd, Mode::from_raw_mode(mode & 0o7777)).map_err(|e| errno(path, e))
    }

    fn set_owner(&self, path: &Path, uid: u32, gid: u32) -> Result<(), PortError> {
        let fd = open_fd(path)?;
        // Invariant : UID et GID viennent d'un handler qui les a validés.
        let (uid, gid) = (
            rustix::fs::Uid::from_raw(uid),
            rustix::fs::Gid::from_raw(gid),
        );
        rustix::fs::fchown(&fd, Some(uid), Some(gid)).map_err(|e| errno(path, e))
    }

    fn create_private_dir(&self, path: &Path) -> Result<(), PortError> {
        let (dir, name) = open_parent(path)?.ok_or_else(|| PortError::Io {
            path: path.to_owned(),
            message: "parent directory does not exist".into(),
        })?;
        rustix::fs::mkdirat(&dir, &name, Mode::from_raw_mode(0o700)).map_err(|e| errno(path, e))?;
        let fd = open_fd(path)?;
        rustix::fs::fchmod(&fd, Mode::from_raw_mode(0o700)).map_err(|e| errno(path, e))
    }

    fn remove_dir(&self, path: &Path) -> Result<(), PortError> {
        let Some((dir, name)) = open_parent(path)? else {
            return Ok(());
        };
        match rustix::fs::unlinkat(&dir, &name, rustix::fs::AtFlags::REMOVEDIR) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(e) => Err(errno(path, e)),
        }
    }

    fn remove_tree(&self, path: &Path) -> Result<(), PortError> {
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_error(path, e)),
            Ok(meta) if meta.is_dir() => {
                // remove_dir_all ne suit pas les liens (CVE-2022-21658 corrigée).
                std::fs::remove_dir_all(path).map_err(|e| io_error(path, e))
            }
            Ok(_) => std::fs::remove_file(path).map_err(|e| io_error(path, e)),
        }
    }

    fn copy_tree(&self, src: &Path, dst: &Path) -> Result<(), PortError> {
        let meta = std::fs::symlink_metadata(src).map_err(|e| io_error(src, e))?;
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(src).map_err(|e| io_error(src, e))?;
            return std::os::unix::fs::symlink(target, dst).map_err(|e| io_error(dst, e));
        }
        if meta.is_dir() {
            std::fs::create_dir(dst).map_err(|e| io_error(dst, e))?;
            let mut entries: Vec<_> = std::fs::read_dir(src)
                .map_err(|e| io_error(src, e))?
                .collect::<Result<_, _>>()
                .map_err(|e| io_error(src, e))?;
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                self.copy_tree(&entry.path(), &dst.join(entry.file_name()))?;
            }
            let mode = meta.permissions().mode() | 0o700;
            return std::fs::set_permissions(dst, std::fs::Permissions::from_mode(mode))
                .map_err(|e| io_error(dst, e));
        }
        if meta.is_file() {
            std::fs::copy(src, dst).map_err(|e| io_error(dst, e))?;
            let mode = meta.permissions().mode() | 0o600;
            return std::fs::set_permissions(dst, std::fs::Permissions::from_mode(mode))
                .map_err(|e| io_error(dst, e));
        }
        Ok(())
    }

    fn run_streaming(
        &self,
        program: &Path,
        args: &[OsString],
        on_line: &mut dyn FnMut(LogStream, &str),
    ) -> Result<Option<i32>, PortError> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| spawn_error(program, e))?;
        let (tx, rx) = mpsc::channel();
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            readers.push(forward(out, LogStream::Stdout, tx.clone()));
        }
        if let Some(err) = child.stderr.take() {
            readers.push(forward(err, LogStream::Stderr, tx.clone()));
        }
        drop(tx);
        for (stream, line) in rx {
            on_line(stream, &String::from_utf8_lossy(&line));
        }
        for reader in readers {
            let _ = reader.join();
        }
        let status = child.wait().map_err(|e| io_error(program, e))?;
        Ok(status.code())
    }

    fn run_capture(
        &self,
        program: &Path,
        args: &[OsString],
        stdin: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<CommandOutput, PortError> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| spawn_error(program, e))?;
        if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
            // Erreur ignorée : un programme qui ne lit pas son entrée est
            // jugé sur son code de sortie.
            let _ = pipe.write_all(input);
        }
        let (tx, rx) = mpsc::channel();
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            readers.push(forward(out, LogStream::Stdout, tx.clone()));
        }
        if let Some(err) = child.stderr.take() {
            readers.push(forward(err, LogStream::Stderr, tx.clone()));
        }
        drop(tx);
        let deadline = Instant::now() + timeout;
        let mut output = CommandOutput::default();
        loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok((stream, mut line)) => {
                    line.push(b'\n');
                    match stream {
                        LogStream::Stderr => output.stderr.extend(line),
                        _ => output.stdout.extend(line),
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(PortError::Timeout(program.display().to_string()));
            }
        }
        for reader in readers {
            let _ = reader.join();
        }
        let status = child.wait().map_err(|e| io_error(program, e))?;
        output.status = status.code();
        Ok(output)
    }

    fn is_executable(&self, path: &Path) -> bool {
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }

    fn canonical(&self, path: &Path) -> Option<PathBuf> {
        std::fs::canonicalize(path).ok()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }

    fn journal(&self, priority: u8, message: &str) {
        let Ok(socket) = UnixDatagram::unbound() else {
            return;
        };
        let message: String = message
            .chars()
            .map(|c| if c == '\n' { ' ' } else { c })
            .collect();
        let payload = format!(
            "MESSAGE={message}\nSYSLOG_IDENTIFIER={SYSLOG_IDENTIFIER}\nPRIORITY={priority}\n"
        );
        // Journald absent (bac à sable, conteneur) : rien à faire.
        let _ = socket.send_to(payload.as_bytes(), &self.journal_socket);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> SysHost {
        SysHost {
            journal_socket: PathBuf::from("/nonexistent/journal/socket"),
        }
    }

    #[test]
    fn exclusive_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("lock");
        let first = host().try_lock(&path).unwrap();
        assert!(first.is_some());
        assert!(host().try_lock(&path).unwrap().is_none());
        drop(first);
        // Un fork concurrent (autres tests) peut garder le descripteur jusqu'à
        // son exec (CLOEXEC) : quelques essais.
        let relocked = (0..100).any(|_| {
            let ok = host().try_lock(&path).unwrap().is_some();
            if !ok {
                std::thread::sleep(Duration::from_millis(10));
            }
            ok
        });
        assert!(relocked);
    }

    #[test]
    fn private_dir_and_modes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("apply-1");
        host().create_private_dir(&dir).unwrap();
        assert!(host().create_private_dir(&dir).is_err());
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o700);
        host().set_mode(&dir, 0o555).unwrap();
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o555);
        host().set_mode(&dir, 0o755).unwrap();
        host().remove_tree(&dir).unwrap();
        host().remove_tree(&dir).unwrap();
    }

    #[test]
    fn processes() {
        let sh = Path::new("/bin/sh");
        if !sh.exists() {
            return;
        }
        let mut lines = Vec::new();
        let code = host()
            .run_streaming(
                sh,
                &["-c".into(), "echo out; echo err >&2; exit 3".into()],
                &mut |s, l| lines.push((s, l.to_owned())),
            )
            .unwrap();
        assert_eq!(code, Some(3));
        lines.sort_by_key(|(s, _)| *s as u8);
        assert!(lines.contains(&(LogStream::Stdout, "out".into())));
        assert!(lines.contains(&(LogStream::Stderr, "err".into())));

        let out = host()
            .run_capture(
                sh,
                &["-c".into(), "cat".into()],
                Some(b"secret"),
                Duration::from_secs(5),
            )
            .unwrap();
        assert!(out.success());
        assert_eq!(out.stdout, b"secret\n");
        let slow = host().run_capture(
            sh,
            &["-c".into(), "sleep 5".into()],
            None,
            Duration::from_millis(100),
        );
        assert!(matches!(slow, Err(PortError::Timeout(_))));
        assert!(matches!(
            host().run_capture(
                Path::new("/nonexistent/prog"),
                &[],
                None,
                Duration::from_secs(1)
            ),
            Err(PortError::Unavailable(_))
        ));
    }
}
