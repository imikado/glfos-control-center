//! Système de fichiers du helper, en root : aucun lien symbolique suivi
//! (`openat` composant par composant, `O_NOFOLLOW`), écritures atomiques
//! (fichier temporaire dans le même dossier, `fsync`, `renameat`, `fsync` du
//! dossier), droits explicites (spec §8.1).
//!
//! **Provisoire** : `glfos-system` (IMPL-02) fournit le même adaptateur
//! (`LocalFileSystem::strict()`). Ce module sera retiré au profit de
//! `glfos_system::helper_ports` dès la fusion de la branche `impl-02`.

use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::path::{Component, Path, PathBuf};

use glfos_core::contract::{FileInfo, FileKind, FileSystem, PortError};
use rustix::fs::{AtFlags, FileType, Mode, OFlags, CWD};
use rustix::io::Errno;

/// Message des erreurs dues à un lien symbolique.
pub const SYMLINK_REFUSED: &str = "symbolic link refused";

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// Système de fichiers strict du helper.
#[derive(Debug, Clone, Copy, Default)]
pub struct StrictFs;

pub(crate) fn errno(path: &Path, e: Errno) -> PortError {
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

pub(crate) fn io_error(path: &Path, e: std::io::Error) -> PortError {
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
pub(crate) fn open_parent(path: &Path) -> Result<Option<(OwnedFd, PathBuf)>, PortError> {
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

fn kind_of(mode: u32) -> FileKind {
    match FileType::from_raw_mode(mode) {
        FileType::RegularFile => FileKind::File,
        FileType::Directory => FileKind::Dir,
        FileType::Symlink => FileKind::Symlink,
        _ => FileKind::Other,
    }
}

/// Ouvre un fichier ou un dossier existant sans suivre de lien (`None` s'il
/// n'existe pas).
pub(crate) fn open_nofollow(path: &Path, flags: OFlags) -> Result<Option<OwnedFd>, PortError> {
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

impl FileSystem for StrictFs {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, PortError> {
        let Some(fd) = open_nofollow(path, OFlags::RDONLY)? else {
            return Ok(None);
        };
        let st = rustix::fs::fstat(&fd).map_err(|e| errno(path, e))?;
        if kind_of(st.st_mode) != FileKind::File {
            return Err(PortError::Io {
                path: path.to_owned(),
                message: "not a regular file".into(),
            });
        }
        let mut out = Vec::new();
        std::fs::File::from(fd)
            .read_to_end(&mut out)
            .map_err(|e| io_error(path, e))?;
        Ok(Some(out))
    }

    fn metadata(&self, path: &Path) -> Result<Option<FileInfo>, PortError> {
        let Some((parent, name)) = open_parent(path)? else {
            return Ok(None);
        };
        match rustix::fs::statat(&parent, &name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(st) => Ok(Some(FileInfo {
                kind: kind_of(st.st_mode),
                mode: st.st_mode & 0o7777,
                uid: st.st_uid,
                gid: st.st_gid,
                len: u64::try_from(st.st_size).unwrap_or(0),
            })),
            Err(Errno::NOENT) => Ok(None),
            Err(e) => Err(errno(path, e)),
        }
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<String>, PortError> {
        let fd = open_nofollow(path, OFlags::RDONLY | OFlags::DIRECTORY)?.ok_or_else(|| {
            PortError::Io {
                path: path.to_owned(),
                message: "no such directory".into(),
            }
        })?;
        let mut names = Vec::new();
        for entry in rustix::fs::Dir::read_from(&fd).map_err(|e| errno(path, e))? {
            let entry = entry.map_err(|e| errno(path, e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name != "." && name != ".." {
                names.push(name);
            }
        }
        names.sort();
        Ok(names)
    }

    fn write_atomic(&self, path: &Path, contents: &[u8], mode: u32) -> Result<(), PortError> {
        let (dir, name) = open_parent(path)?.ok_or_else(|| PortError::Io {
            path: path.to_owned(),
            message: "parent directory does not exist".into(),
        })?;
        let tmp = format!(
            ".{}.glfos-tmp-{}",
            name.to_string_lossy(),
            std::process::id()
        );
        let _ = rustix::fs::unlinkat(&dir, tmp.as_str(), AtFlags::empty());
        let fd = rustix::fs::openat(
            &dir,
            tmp.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )
        .map_err(|e| errno(path, e))?;
        let result = (|| {
            let mut file = std::fs::File::from(fd);
            file.write_all(contents).map_err(|e| io_error(path, e))?;
            rustix::fs::fchmod(&file, Mode::from_raw_mode(mode & 0o7777))
                .map_err(|e| errno(path, e))?;
            rustix::fs::fsync(&file).map_err(|e| errno(path, e))?;
            if let Ok(st) = rustix::fs::statat(&dir, &name, AtFlags::SYMLINK_NOFOLLOW) {
                if kind_of(st.st_mode) == FileKind::Dir {
                    return Err(PortError::Io {
                        path: path.to_owned(),
                        message: "is a directory".into(),
                    });
                }
            }
            rustix::fs::renameat(&dir, tmp.as_str(), &dir, &name).map_err(|e| errno(path, e))?;
            rustix::fs::fsync(&dir).map_err(|e| errno(path, e))
        })();
        if result.is_err() {
            let _ = rustix::fs::unlinkat(&dir, tmp.as_str(), AtFlags::empty());
        }
        result
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        let Some((dir, name)) = open_parent(path)? else {
            return Ok(());
        };
        match rustix::fs::statat(&dir, &name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(st) if kind_of(st.st_mode) == FileKind::Dir => {
                return Err(PortError::Io {
                    path: path.to_owned(),
                    message: "is a directory".into(),
                })
            }
            Err(Errno::NOENT) => return Ok(()),
            _ => {}
        }
        match rustix::fs::unlinkat(&dir, &name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => {}
            Err(e) => return Err(errno(path, e)),
        }
        rustix::fs::fsync(&dir).map_err(|e| errno(path, e))
    }

    fn create_dir_all(&self, path: &Path, mode: u32) -> Result<(), PortError> {
        let parts = components(path)?;
        let mut dir =
            rustix::fs::openat(CWD, "/", DIR_FLAGS, Mode::empty()).map_err(|e| errno(path, e))?;
        for part in parts {
            dir = match rustix::fs::openat(&dir, part, DIR_FLAGS, Mode::empty()) {
                Ok(fd) => fd,
                Err(Errno::NOENT) => {
                    match rustix::fs::mkdirat(&dir, part, Mode::from_raw_mode(0o700)) {
                        Ok(()) | Err(Errno::EXIST) => {}
                        Err(e) => return Err(errno(path, e)),
                    }
                    let created = rustix::fs::openat(&dir, part, DIR_FLAGS, Mode::empty())
                        .map_err(|e| errno(path, e))?;
                    rustix::fs::fchmod(&created, Mode::from_raw_mode(mode & 0o7777))
                        .map_err(|e| errno(path, e))?;
                    rustix::fs::fsync(&dir).map_err(|e| errno(path, e))?;
                    created
                }
                Err(e) => return Err(errno(path, e)),
            };
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_read_and_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let fs = StrictFs;
        let dir = tmp.path().join("a/b");
        fs.create_dir_all(&dir, 0o755).unwrap();
        let file = dir.join("f.nix");
        assert_eq!(fs.read(&file).unwrap(), None);
        fs.write_atomic(&file, b"one", 0o444).unwrap();
        fs.write_atomic(&file, b"two", 0o444).unwrap();
        assert_eq!(fs.read(&file).unwrap().as_deref(), Some(&b"two"[..]));
        let info = fs.metadata(&file).unwrap().unwrap();
        assert_eq!((info.kind, info.mode), (FileKind::File, 0o444));
        assert_eq!(fs.list_dir(&dir).unwrap(), ["f.nix"]);

        // Lien symbolique : jamais suivi, ni comme fichier ni comme dossier.
        std::os::unix::fs::symlink(&dir, tmp.path().join("link")).unwrap();
        assert!(fs.read(&tmp.path().join("link/f.nix")).is_err());
        assert!(fs
            .write_atomic(&tmp.path().join("link/g.nix"), b"x", 0o644)
            .is_err());
        std::os::unix::fs::symlink(&file, dir.join("l.nix")).unwrap();
        assert!(fs.read(&dir.join("l.nix")).is_err());
        assert_eq!(
            fs.metadata(&dir.join("l.nix")).unwrap().map(|i| i.kind),
            Some(FileKind::Symlink)
        );

        fs.remove_file(&file).unwrap();
        fs.remove_file(&file).unwrap();
        assert_eq!(fs.metadata(&file).unwrap(), None);
        assert_eq!(fs.metadata(&tmp.path().join("x/y/z")).unwrap(), None);
        assert!(fs.read(Path::new("relative")).is_err());
    }
}
