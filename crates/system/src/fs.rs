//! Accès aux fichiers (port [`FileSystem`], spec §4.2, §8.1).
//!
//! - **Écriture atomique** : fichier temporaire dans le même dossier
//!   (`O_CREAT | O_EXCL | O_NOFOLLOW`), écriture, droits explicites
//!   (`fchmod`, indépendant de l'umask), `fsync`, `renameat`, puis `fsync` du
//!   dossier.
//! - **Aucun lien symbolique suivi lors d'une écriture** : le chemin est
//!   parcouru composant par composant depuis `/` avec `openat(…, O_NOFOLLOW |
//!   O_DIRECTORY)`. Un composant qui est un lien fait échouer l'opération
//!   ([`PortError::Io`] avec le message [`SYMLINK_REFUSED`]).
//! - **Lectures** : selon la [`SymlinkPolicy`]. Le helper (root) refuse les
//!   liens partout ; l'interface (utilisateur) les suit, car des fichiers de
//!   `/etc` fournis par NixOS (`environment.etc`) sont des liens vers
//!   `/etc/static`.
//! - Un fichier spécial (FIFO, périphérique) n'est jamais lu : ouverture
//!   `O_NONBLOCK`, puis refus de tout ce qui n'est pas un fichier ordinaire.
//!
//! Tout est utilisable par le helper en root : aucune dépendance GTK ni glib,
//! aucun `unsafe` (appels système par `rustix`).
//!
//! **Bloquant** : à appeler hors du thread GTK (§7).

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use glfos_core::contract::{FileInfo, FileKind, FileSystem, PortError};
use rustix::fs::{AtFlags, FileType, Mode, OFlags, CWD};
use rustix::io::Errno;

/// Message d'erreur d'un lien symbolique refusé (§8.1).
pub const SYMLINK_REFUSED: &str = "symbolic link refused";

/// Traitement des liens symboliques en **lecture** (les écritures les
/// refusent toujours).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SymlinkPolicy {
    /// Aucun lien suivi, ni dans les dossiers parents ni pour le fichier lu :
    /// helper root (§8.1).
    #[default]
    Refuse,
    /// Les lectures suivent les liens (interface, côté utilisateur).
    FollowOnRead,
}

/// Implémentation de [`FileSystem`] sur le système de fichiers local.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalFileSystem {
    policy: SymlinkPolicy,
}

impl LocalFileSystem {
    /// Adaptateur avec la politique donnée.
    pub fn new(policy: SymlinkPolicy) -> Self {
        LocalFileSystem { policy }
    }

    /// Adaptateur du helper (root) : aucun lien suivi.
    pub fn strict() -> Self {
        LocalFileSystem::new(SymlinkPolicy::Refuse)
    }

    /// Adaptateur de l'interface : les lectures suivent les liens.
    pub fn for_user() -> Self {
        LocalFileSystem::new(SymlinkPolicy::FollowOnRead)
    }

    /// Politique de lecture.
    pub fn policy(&self) -> SymlinkPolicy {
        self.policy
    }

    fn reads_follow(&self) -> bool {
        self.policy == SymlinkPolicy::FollowOnRead
    }
}

/// Erreur d'entrée/sortie sur `path`.
pub(crate) fn io_error(path: &Path, message: impl std::fmt::Display) -> PortError {
    PortError::Io {
        path: path.to_path_buf(),
        message: message.to_string(),
    }
}

fn errno_error(path: &Path, errno: Errno) -> PortError {
    io_error(path, std::io::Error::from(errno))
}

/// Chemin absolu découpé : composants « normaux » (sans `.`), refus de `..`.
fn components(path: &Path) -> Result<Vec<&OsStr>, PortError> {
    if !path.is_absolute() {
        return Err(io_error(path, "path must be absolute"));
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(part) => parts.push(part),
            Component::ParentDir => return Err(io_error(path, "'..' is not allowed in a path")),
            Component::Prefix(_) => return Err(io_error(path, "unsupported path prefix")),
        }
    }
    Ok(parts)
}

/// Dossier parent ouvert et nom final d'un chemin.
struct Parent {
    dir: OwnedFd,
    name: PathBuf,
}

/// Issue de l'ouverture d'un dossier.
enum DirLookup {
    Found(OwnedFd),
    /// Un composant n'existe pas.
    Missing,
}

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW);

/// Ouvre un dossier composant par composant, **sans suivre aucun lien**.
fn open_dir_strict(path: &Path, parts: &[&OsStr]) -> Result<DirLookup, PortError> {
    let mut dir =
        rustix::fs::openat(CWD, "/", DIR_FLAGS, Mode::empty()).map_err(|e| errno_error(path, e))?;
    for part in parts {
        match rustix::fs::openat(&dir, *part, DIR_FLAGS, Mode::empty()) {
            Ok(next) => dir = next,
            Err(Errno::NOENT) => return Ok(DirLookup::Missing),
            Err(e @ (Errno::LOOP | Errno::NOTDIR)) => {
                return Err(classify_not_dir(&dir, part, path, e));
            }
            Err(e) => return Err(errno_error(path, e)),
        }
    }
    Ok(DirLookup::Found(dir))
}

/// `ELOOP`/`ENOTDIR` : lien symbolique (refusé) ou fichier à la place d'un dossier.
fn classify_not_dir(dir: &OwnedFd, part: &OsStr, path: &Path, errno: Errno) -> PortError {
    match rustix::fs::statat(dir, part, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(st) if FileType::from_raw_mode(st.st_mode) == FileType::Symlink => io_error(
            path,
            format!("{SYMLINK_REFUSED}: {}", part.to_string_lossy()),
        ),
        _ => errno_error(path, errno),
    }
}

/// Ouvre un dossier en suivant les liens (lectures de l'interface).
fn open_dir_follow(path: &Path) -> Result<DirLookup, PortError> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    match rustix::fs::openat(CWD, path, flags, Mode::empty()) {
        Ok(fd) => Ok(DirLookup::Found(fd)),
        Err(Errno::NOENT) => Ok(DirLookup::Missing),
        Err(e) => Err(errno_error(path, e)),
    }
}

fn open_dir(path: &Path, follow: bool) -> Result<DirLookup, PortError> {
    let parts = components(path)?;
    if follow {
        open_dir_follow(path)
    } else {
        open_dir_strict(path, &parts)
    }
}

/// Parent d'un chemin de fichier ; `None` si un dossier parent n'existe pas.
fn open_parent(path: &Path, follow: bool) -> Result<Option<Parent>, PortError> {
    let parts = components(path)?;
    let Some((name, dirs)) = parts.split_last() else {
        return Err(io_error(path, "path has no file name"));
    };
    let lookup = if follow {
        let mut parent = PathBuf::from("/");
        parent.extend(dirs);
        open_dir_follow(&parent)?
    } else {
        open_dir_strict(path, dirs)?
    };
    Ok(match lookup {
        DirLookup::Found(dir) => Some(Parent {
            dir,
            name: PathBuf::from(name),
        }),
        DirLookup::Missing => None,
    })
}

fn require_parent(path: &Path) -> Result<Parent, PortError> {
    open_parent(path, false)?.ok_or_else(|| io_error(path, "parent directory does not exist"))
}

fn kind_of(mode: u32) -> FileKind {
    match FileType::from_raw_mode(mode) {
        FileType::RegularFile => FileKind::File,
        FileType::Directory => FileKind::Dir,
        FileType::Symlink => FileKind::Symlink,
        _ => FileKind::Other,
    }
}

fn info_of(st: &rustix::fs::Stat) -> FileInfo {
    FileInfo {
        kind: kind_of(st.st_mode),
        mode: st.st_mode & 0o7777,
        uid: st.st_uid,
        gid: st.st_gid,
        // Une taille négative n'existe pas pour un fichier réel.
        len: u64::try_from(st.st_size).unwrap_or(0),
    }
}

/// Lit un fichier ordinaire ; `Ok(None)` s'il est absent.
fn read_file(path: &Path, follow: bool) -> Result<Option<Vec<u8>>, PortError> {
    let Some(parent) = open_parent(path, follow)? else {
        return Ok(None);
    };
    let mut flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK;
    if !follow {
        flags |= OFlags::NOFOLLOW;
    }
    let fd = match rustix::fs::openat(&parent.dir, &parent.name, flags, Mode::empty()) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(None),
        Err(e @ Errno::LOOP) => {
            return Err(classify_not_dir(
                &parent.dir,
                parent.name.as_os_str(),
                path,
                e,
            ))
        }
        Err(e) => return Err(errno_error(path, e)),
    };
    let st = rustix::fs::fstat(&fd).map_err(|e| errno_error(path, e))?;
    if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile {
        return Err(io_error(path, "not a regular file"));
    }
    let mut file = File::from(fd);
    let mut content = Vec::with_capacity(usize::try_from(st.st_size).unwrap_or(0));
    file.read_to_end(&mut content)
        .map_err(|e| io_error(path, e))?;
    Ok(Some(content))
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_name() -> String {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(".glfos-cc-tmp.{}.{n}", std::process::id())
}

/// Écriture atomique dans un dossier déjà ouvert (voir l'en-tête du module).
fn write_atomic_in(
    dir: &OwnedFd,
    name: &Path,
    path: &Path,
    contents: &[u8],
    mode: u32,
) -> Result<(), PortError> {
    let tmp = temp_name();
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fd = rustix::fs::openat(dir, tmp.as_str(), flags, Mode::from_raw_mode(0o600))
        .map_err(|e| errno_error(path, e))?;
    let result = (|| {
        let mut file = File::from(fd);
        file.write_all(contents).map_err(|e| io_error(path, e))?;
        rustix::fs::fchmod(&file, Mode::from_raw_mode(mode & 0o7777))
            .map_err(|e| errno_error(path, e))?;
        rustix::fs::fsync(&file).map_err(|e| errno_error(path, e))?;
        drop(file);
        rustix::fs::renameat(dir, tmp.as_str(), dir, name).map_err(|e| errno_error(path, e))?;
        rustix::fs::fsync(dir).map_err(|e| errno_error(path, e))
    })();
    if result.is_err() {
        // Nettoyage au mieux : le fichier temporaire peut déjà avoir été renommé.
        let _ = rustix::fs::unlinkat(dir, tmp.as_str(), AtFlags::empty());
    }
    result
}

impl FileSystem for LocalFileSystem {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, PortError> {
        read_file(path, self.reads_follow())
    }

    fn metadata(&self, path: &Path) -> Result<Option<FileInfo>, PortError> {
        if components(path)?.is_empty() {
            let st = rustix::fs::stat("/").map_err(|e| errno_error(path, e))?;
            return Ok(Some(info_of(&st)));
        }
        let Some(parent) = open_parent(path, self.reads_follow())? else {
            return Ok(None);
        };
        match rustix::fs::statat(&parent.dir, &parent.name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(st) => Ok(Some(info_of(&st))),
            Err(Errno::NOENT) => Ok(None),
            Err(e) => Err(errno_error(path, e)),
        }
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<String>, PortError> {
        let dir = match open_dir(path, self.reads_follow())? {
            DirLookup::Found(dir) => dir,
            DirLookup::Missing => return Err(io_error(path, "directory does not exist")),
        };
        let mut names = Vec::new();
        let entries = rustix::fs::Dir::read_from(&dir).map_err(|e| errno_error(path, e))?;
        for entry in entries {
            let entry = entry.map_err(|e| errno_error(path, e))?;
            let name = entry.file_name().to_bytes();
            if name == b"." || name == b".." {
                continue;
            }
            match std::str::from_utf8(name) {
                Ok(name) => names.push(name.to_owned()),
                Err(_) => {
                    return Err(io_error(
                        path,
                        format!(
                            "non UTF-8 file name {:?}",
                            OsStr::from_bytes(name).to_string_lossy()
                        ),
                    ))
                }
            }
        }
        names.sort();
        Ok(names)
    }

    fn write_atomic(&self, path: &Path, contents: &[u8], mode: u32) -> Result<(), PortError> {
        let parent = require_parent(path)?;
        // Refus explicite si la destination est un lien : `renameat` le
        // remplacerait sans le suivre, mais c'est le signe d'une arborescence
        // modifiée par un tiers (§8.1).
        if let Ok(st) = rustix::fs::statat(&parent.dir, &parent.name, AtFlags::SYMLINK_NOFOLLOW) {
            match FileType::from_raw_mode(st.st_mode) {
                FileType::RegularFile => {}
                FileType::Symlink => return Err(io_error(path, SYMLINK_REFUSED)),
                _ => return Err(io_error(path, "destination is not a regular file")),
            }
        }
        write_atomic_in(&parent.dir, &parent.name, path, contents, mode)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        let Some(parent) = open_parent(path, false)? else {
            return Ok(());
        };
        match rustix::fs::unlinkat(&parent.dir, &parent.name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => {}
            Err(e) => return Err(errno_error(path, e)),
        }
        rustix::fs::fsync(&parent.dir).map_err(|e| errno_error(path, e))
    }

    fn create_dir_all(&self, path: &Path, mode: u32) -> Result<(), PortError> {
        let parts = components(path)?;
        let mut dir = rustix::fs::openat(CWD, "/", DIR_FLAGS, Mode::empty())
            .map_err(|e| errno_error(path, e))?;
        for part in parts {
            let next = match rustix::fs::openat(&dir, part, DIR_FLAGS, Mode::empty()) {
                Ok(next) => next,
                Err(Errno::NOENT) => {
                    match rustix::fs::mkdirat(&dir, part, Mode::from_raw_mode(0o700)) {
                        Ok(()) | Err(Errno::EXIST) => {}
                        Err(e) => return Err(errno_error(path, e)),
                    }
                    let created = rustix::fs::openat(&dir, part, DIR_FLAGS, Mode::empty())
                        .map_err(|e| errno_error(path, e))?;
                    // Droits explicites, indépendants de l'umask.
                    rustix::fs::fchmod(&created, Mode::from_raw_mode(mode & 0o7777))
                        .map_err(|e| errno_error(path, e))?;
                    rustix::fs::fsync(&dir).map_err(|e| errno_error(path, e))?;
                    created
                }
                Err(e @ (Errno::LOOP | Errno::NOTDIR)) => {
                    return Err(classify_not_dir(&dir, part, path, e))
                }
                Err(e) => return Err(errno_error(path, e)),
            };
            dir = next;
        }
        Ok(())
    }
}

/// Résultat de [`copy_tree`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CopyStats {
    /// Fichiers ordinaires copiés.
    pub files: usize,
    /// Dossiers créés.
    pub dirs: usize,
    /// Liens symboliques recréés à l'identique (jamais suivis).
    pub symlinks: usize,
}

/// Copie récursive de `src` vers `dst` (qui ne doit pas exister), **sans
/// suivre aucun lien** : un lien est recréé tel quel, les fichiers spéciaux
/// sont ignorés. Droits conservés (`st_mode & 0o7777`), propriétaire non
/// modifié (celui qui copie).
///
/// Sert à la pré-évaluation sur une copie temporaire de `/etc/nixos`
/// (§5.1 étape 8). `skip` reçoit le chemin relatif de chaque entrée et
/// renvoie `true` pour l'ignorer (ex. `.git`, `result`).
pub fn copy_tree(
    src: &Path,
    dst: &Path,
    skip: &dyn Fn(&Path) -> bool,
) -> Result<CopyStats, PortError> {
    let src_dir = match open_dir_strict(src, &components(src)?)? {
        DirLookup::Found(dir) => dir,
        DirLookup::Missing => return Err(io_error(src, "directory does not exist")),
    };
    let parent = require_parent(dst)?;
    let st = rustix::fs::fstat(&src_dir).map_err(|e| errno_error(src, e))?;
    rustix::fs::mkdirat(&parent.dir, &parent.name, Mode::from_raw_mode(0o700))
        .map_err(|e| errno_error(dst, e))?;
    let dst_dir = rustix::fs::openat(&parent.dir, &parent.name, DIR_FLAGS, Mode::empty())
        .map_err(|e| errno_error(dst, e))?;
    let mut stats = CopyStats {
        dirs: 1,
        ..CopyStats::default()
    };
    copy_dir_contents(
        &src_dir,
        &dst_dir,
        src,
        dst,
        Path::new(""),
        skip,
        &mut stats,
    )?;
    rustix::fs::fchmod(&dst_dir, Mode::from_raw_mode(st.st_mode & 0o7777))
        .map_err(|e| errno_error(dst, e))?;
    Ok(stats)
}

fn copy_dir_contents(
    src_dir: &OwnedFd,
    dst_dir: &OwnedFd,
    src_root: &Path,
    dst_root: &Path,
    relative: &Path,
    skip: &dyn Fn(&Path) -> bool,
    stats: &mut CopyStats,
) -> Result<(), PortError> {
    let src_path = src_root.join(relative);
    let dst_path = dst_root.join(relative);
    let mut names = Vec::new();
    for entry in rustix::fs::Dir::read_from(src_dir).map_err(|e| errno_error(&src_path, e))? {
        let entry = entry.map_err(|e| errno_error(&src_path, e))?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            names.push(PathBuf::from(OsStr::from_bytes(name)));
        }
    }
    names.sort();
    for name in names {
        let rel = relative.join(&name);
        if skip(&rel) {
            continue;
        }
        let from = src_root.join(&rel);
        let st = rustix::fs::statat(src_dir, &name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|e| errno_error(&from, e))?;
        let mode = Mode::from_raw_mode(st.st_mode & 0o7777);
        match FileType::from_raw_mode(st.st_mode) {
            FileType::RegularFile => {
                let fd = rustix::fs::openat(
                    src_dir,
                    &name,
                    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(|e| errno_error(&from, e))?;
                let mut content = Vec::new();
                File::from(fd)
                    .read_to_end(&mut content)
                    .map_err(|e| io_error(&from, e))?;
                let to = dst_path.join(&name);
                write_atomic_in(dst_dir, &name, &to, &content, mode.as_raw_mode())?;
                stats.files += 1;
            }
            FileType::Directory => {
                let sub_src = rustix::fs::openat(src_dir, &name, DIR_FLAGS, Mode::empty())
                    .map_err(|e| errno_error(&from, e))?;
                let to = dst_path.join(&name);
                rustix::fs::mkdirat(dst_dir, &name, Mode::from_raw_mode(0o700))
                    .map_err(|e| errno_error(&to, e))?;
                let sub_dst = rustix::fs::openat(dst_dir, &name, DIR_FLAGS, Mode::empty())
                    .map_err(|e| errno_error(&to, e))?;
                stats.dirs += 1;
                copy_dir_contents(&sub_src, &sub_dst, src_root, dst_root, &rel, skip, stats)?;
                rustix::fs::fchmod(&sub_dst, mode).map_err(|e| errno_error(&to, e))?;
            }
            FileType::Symlink => {
                let target = rustix::fs::readlinkat(src_dir, &name, Vec::new())
                    .map_err(|e| errno_error(&from, e))?;
                let to = dst_path.join(&name);
                rustix::fs::symlinkat(target.as_c_str(), dst_dir, &name)
                    .map_err(|e| errno_error(&to, e))?;
                stats.symlinks += 1;
            }
            _ => {}
        }
    }
    rustix::fs::fsync(dst_dir.as_fd()).map_err(|e| errno_error(&dst_path, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn fs() -> LocalFileSystem {
        LocalFileSystem::strict()
    }

    #[test]
    fn write_read_round_trip_with_explicit_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("a.nix");
        fs().write_atomic(&path, b"{ }\n", 0o444).unwrap();
        assert_eq!(fs().read(&path).unwrap().unwrap(), b"{ }\n");
        let info = fs().metadata(&path).unwrap().unwrap();
        assert_eq!(info.kind, FileKind::File);
        assert_eq!(info.mode, 0o444);
        assert_eq!(info.len, 4);
        // Remplacement d'un fichier existant (même en 0444 : rename du dossier).
        fs().write_atomic(&path, b"{ a = 1; }\n", 0o644).unwrap();
        assert_eq!(fs().read(&path).unwrap().unwrap(), b"{ a = 1; }\n");
        assert_eq!(fs().metadata(&path).unwrap().unwrap().mode, 0o644);
        // Aucun fichier temporaire laissé.
        assert_eq!(fs().list_dir(tmp.path()).unwrap(), ["a.nix"]);
    }

    #[test]
    fn absent_is_none_but_other_errors_are_errors() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(fs().read(&tmp.path().join("missing")).unwrap(), None);
        assert_eq!(fs().read(&tmp.path().join("no/such/dir/f")).unwrap(), None);
        assert_eq!(fs().metadata(&tmp.path().join("missing")).unwrap(), None);
        // Un dossier n'est pas un fichier lisible.
        assert!(fs().read(tmp.path()).is_err());
        // Chemin relatif ou avec `..` : refusé.
        assert!(fs().read(Path::new("relative")).is_err());
        assert!(fs().read(&tmp.path().join("../x")).is_err());
    }

    #[test]
    fn symlinks_are_never_followed_by_writes() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("f"), b"secret").unwrap();
        symlink(&real, tmp.path().join("link")).unwrap();
        symlink(real.join("f"), tmp.path().join("flink")).unwrap();

        // Dossier parent lien : refus d'écrire, de lire (strict), de créer.
        let err = fs()
            .write_atomic(&tmp.path().join("link/new"), b"x", 0o644)
            .unwrap_err();
        assert!(err.to_string().contains(SYMLINK_REFUSED), "{err}");
        assert!(!real.join("new").exists());
        let err = fs().read(&tmp.path().join("link/f")).unwrap_err();
        assert!(err.to_string().contains(SYMLINK_REFUSED), "{err}");
        assert!(fs()
            .create_dir_all(&tmp.path().join("link/sub"), 0o755)
            .is_err());

        // Fichier final lien : refusé en écriture et en lecture stricte.
        let err = fs()
            .write_atomic(&tmp.path().join("flink"), b"x", 0o644)
            .unwrap_err();
        assert!(err.to_string().contains(SYMLINK_REFUSED), "{err}");
        assert_eq!(std::fs::read(real.join("f")).unwrap(), b"secret");
        assert!(fs().read(&tmp.path().join("flink")).is_err());

        // metadata ne suit jamais le lien final.
        let info = fs().metadata(&tmp.path().join("flink")).unwrap().unwrap();
        assert_eq!(info.kind, FileKind::Symlink);

        // Côté utilisateur, les lectures suivent.
        let user = LocalFileSystem::for_user();
        assert_eq!(
            user.read(&tmp.path().join("link/f")).unwrap().unwrap(),
            b"secret"
        );
        assert_eq!(
            user.read(&tmp.path().join("flink")).unwrap().unwrap(),
            b"secret"
        );

        // Suppression d'un lien : le lien seul disparaît.
        fs().remove_file(&tmp.path().join("flink")).unwrap();
        assert!(real.join("f").exists());
    }

    #[test]
    fn create_dir_all_sets_mode_and_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a/b/c");
        fs().create_dir_all(&dir, 0o750).unwrap();
        fs().create_dir_all(&dir, 0o750).unwrap();
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o750);
        assert_eq!(fs().metadata(&dir).unwrap().unwrap().kind, FileKind::Dir);
        // Un fichier à la place d'un dossier : erreur.
        std::fs::write(tmp.path().join("file"), b"").unwrap();
        assert!(fs()
            .create_dir_all(&tmp.path().join("file/sub"), 0o755)
            .is_err());
    }

    #[test]
    fn remove_and_list() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["b", "a", "c"] {
            fs().write_atomic(&tmp.path().join(name), b"", 0o600)
                .unwrap();
        }
        assert_eq!(fs().list_dir(tmp.path()).unwrap(), ["a", "b", "c"]);
        fs().remove_file(&tmp.path().join("b")).unwrap();
        fs().remove_file(&tmp.path().join("b")).unwrap();
        fs().remove_file(&tmp.path().join("no/dir")).unwrap();
        assert_eq!(fs().list_dir(tmp.path()).unwrap(), ["a", "c"]);
        assert!(fs().list_dir(&tmp.path().join("missing")).is_err());
    }

    #[test]
    fn write_into_missing_directory_fails() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(fs()
            .write_atomic(&tmp.path().join("missing/f"), b"x", 0o644)
            .is_err());
    }

    #[test]
    fn read_expected_gives_fingerprint() {
        use glfos_panel_api::{ExpectedFile, Fingerprint};
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("f");
        let (content, expected) = fs().read_expected(&path).unwrap();
        assert_eq!((content, expected), (None, ExpectedFile::Absent));
        fs().write_atomic(&path, b"abc", 0o644).unwrap();
        let (_, expected) = fs().read_expected(&path).unwrap();
        assert_eq!(expected, ExpectedFile::Sha256(Fingerprint::of(b"abc")));
    }

    #[test]
    fn copy_tree_keeps_modes_and_links_without_following() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        std::fs::create_dir_all(src.join("customConfig/GLF-Apps")).unwrap();
        std::fs::write(src.join("flake.nix"), b"{ }").unwrap();
        std::fs::write(src.join("customConfig/GLF-Apps/x.nix"), b"{ }").unwrap();
        std::fs::set_permissions(
            src.join("customConfig/GLF-Apps/x.nix"),
            std::fs::Permissions::from_mode(0o444),
        )
        .unwrap();
        symlink("/nix/store/nothing", src.join("result")).unwrap();
        std::fs::create_dir(src.join(".git")).unwrap();
        std::fs::write(src.join(".git/HEAD"), b"ref").unwrap();

        let dst = tmp.path().join("dst");
        let stats = copy_tree(&src, &dst, &|rel| rel == Path::new(".git")).unwrap();
        assert_eq!(
            stats,
            CopyStats {
                files: 2,
                dirs: 3,
                symlinks: 1
            }
        );
        assert_eq!(std::fs::read(dst.join("flake.nix")).unwrap(), b"{ }");
        let mode = std::fs::metadata(dst.join("customConfig/GLF-Apps/x.nix"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o7777, 0o444);
        assert_eq!(
            std::fs::read_link(dst.join("result")).unwrap(),
            Path::new("/nix/store/nothing")
        );
        assert!(!dst.join(".git").exists());
        // Destination existante : refus.
        assert!(copy_tree(&src, &dst, &|_| false).is_err());
    }
}
