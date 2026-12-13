//! Opérations système propres au helper (verrous, droits, dossier préparé,
//! programmes externes, journald), hors des ports partagés de `glfos-core`.
//!
//! [`Host`] est un trait pour que la séquence d'application reste testable ;
//! [`SysHost`] est l'implémentation réelle (rustix, sans `unsafe`).

use std::any::Any;
use std::ffi::OsString;
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use glfos_core::contract::PortError;
use glfos_panel_api::{CommandOutput, LogStream};
use glfos_system::command::{self, CommandSpec, OutputStream};
use rustix::fs::{FlockOperation, Mode, OFlags, CWD};
use rustix::io::Errno;

// ----- ouvertures sans lien symbolique (verrous, droits, dossiers privés)

/// Message des erreurs dues à un lien symbolique.
const SYMLINK_REFUSED: &str = "symbolic link refused";

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

fn errno(path: &Path, e: Errno) -> PortError {
    let message = if e == Errno::LOOP || e == Errno::NOTDIR {
        format!("{SYMLINK_REFUSED} or not a directory ({e})")
    } else {
        e.to_string()
    };
    PortError::Io {
        path: path.to_owned(),
        message,
    }
}

fn io_error(path: &Path, e: std::io::Error) -> PortError {
    PortError::Io {
        path: path.to_owned(),
        message: e.to_string(),
    }
}

/// Composants normaux d'un chemin absolu ; refuse `..` et les chemins relatifs.
fn components(path: &Path) -> Result<Vec<&std::ffi::OsStr>, PortError> {
    if !path.is_absolute() {
        return Err(PortError::Other(format!(
            "{}: absolute path expected",
            path.display()
        )));
    }
    let mut out = Vec::new();
    for c in path.components() {
        match c {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(part) => out.push(part),
            _ => {
                return Err(PortError::Other(format!(
                    "{}: '..' refused",
                    path.display()
                )))
            }
        }
    }
    Ok(out)
}

/// Dossier parent ouvert sans suivre de lien, et nom du dernier composant.
/// `Ok(None)` si un dossier intermédiaire n'existe pas.
fn open_parent(path: &Path) -> Result<Option<(OwnedFd, PathBuf)>, PortError> {
    let parts = components(path)?;
    let Some((name, dirs)) = parts.split_last() else {
        return Err(PortError::Other("the root directory is not a file".into()));
    };
    let mut dir =
        rustix::fs::openat(CWD, "/", DIR_FLAGS, Mode::empty()).map_err(|e| errno(path, e))?;
    for part in dirs {
        dir = match rustix::fs::openat(&dir, *part, DIR_FLAGS, Mode::empty()) {
            Ok(fd) => fd,
            Err(Errno::NOENT) => return Ok(None),
            Err(e) => return Err(errno(path, e)),
        };
    }
    Ok(Some((dir, PathBuf::from(name))))
}

/// Ouvre un fichier ou un dossier existant sans suivre de lien (`None` s'il
/// n'existe pas).
fn open_nofollow(path: &Path, flags: OFlags) -> Result<Option<OwnedFd>, PortError> {
    let Some((parent, name)) = open_parent(path)? else {
        return Ok(None);
    };
    match rustix::fs::openat(
        &parent,
        &name,
        flags | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => Ok(Some(fd)),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(errno(path, e)),
    }
}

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

    fn run_streaming(
        &self,
        program: &Path,
        args: &[OsString],
        on_line: &mut dyn FnMut(LogStream, &str),
    ) -> Result<Option<i32>, PortError> {
        // Sans délai : une reconstruction peut durer longtemps (§5.8).
        let spec = CommandSpec::new(program).args(args).timeout(None);
        let status = command::run_streaming(spec, &mut |stream, line| {
            let stream = match stream {
                OutputStream::Stdout => LogStream::Stdout,
                OutputStream::Stderr => LogStream::Stderr,
            };
            on_line(stream, line);
        })?;
        Ok(status.code())
    }

    fn run_capture(
        &self,
        program: &Path,
        args: &[OsString],
        stdin: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<CommandOutput, PortError> {
        let mut spec = CommandSpec::new(program).args(args).timeout(Some(timeout));
        if let Some(input) = stdin {
            spec = spec.stdin_bytes(input);
        }
        let out = command::run(spec)?;
        Ok(CommandOutput {
            status: out.status.code(),
            stdout: out.stdout,
            stderr: out.stderr,
        })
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
        assert_eq!(out.stdout, b"secret");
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
