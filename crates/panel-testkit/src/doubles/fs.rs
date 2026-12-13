//! Système de fichiers en mémoire ([`MemFs`]), avec pannes injectables et
//! journal des appels.
//!
//! Il reproduit les règles de l'adaptateur réel (`glfos-system`,
//! `LocalFileSystem`) qui comptent pour les panneaux :
//! - lire un fichier absent (même dans un dossier absent) donne `Ok(None)` ;
//! - toute autre panne (droits, lien, E/S) est une **erreur**, jamais « absent » ;
//! - `list_dir` d'un dossier absent est une erreur ;
//! - une écriture refuse un lien symbolique et un dossier parent absent ;
//! - `remove_file` d'un fichier absent n'est pas une erreur.
//!
//! Les chemins sont des chemins **réels** (déjà résolus par
//! [`SystemPaths`](glfos_core::SystemPaths)), comme pour le vrai port.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use glfos_core::contract::{FileInfo, FileKind, FileSystem, PortError};

use crate::calls::{lock, CallLog};

/// Un appel reçu par [`MemFs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsCall {
    /// `read`.
    Read(PathBuf),
    /// `metadata`.
    Metadata(PathBuf),
    /// `list_dir`.
    ListDir(PathBuf),
    /// `write_atomic`.
    Write {
        /// Fichier écrit.
        path: PathBuf,
        /// Droits demandés.
        mode: u32,
        /// Taille écrite.
        len: usize,
    },
    /// `remove_file`.
    Remove(PathBuf),
    /// `create_dir_all`.
    CreateDir(PathBuf),
}

impl FsCall {
    /// Chemin concerné par l'appel.
    pub fn path(&self) -> &Path {
        match self {
            FsCall::Read(p)
            | FsCall::Metadata(p)
            | FsCall::ListDir(p)
            | FsCall::Remove(p)
            | FsCall::CreateDir(p) => p,
            FsCall::Write { path, .. } => path,
        }
    }

    /// Vrai pour un appel qui modifie l'arborescence.
    pub fn is_write(&self) -> bool {
        matches!(
            self,
            FsCall::Write { .. } | FsCall::Remove(_) | FsCall::CreateDir(_)
        )
    }
}

/// Entrée de l'arborescence en mémoire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// Fichier ordinaire.
    File {
        /// Contenu.
        content: Vec<u8>,
        /// Droits.
        mode: u32,
    },
    /// Dossier.
    Dir {
        /// Droits.
        mode: u32,
    },
    /// Lien symbolique (jamais suivi en écriture).
    Symlink {
        /// Cible.
        target: PathBuf,
    },
}

/// Panne injectée sur un chemin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsFault {
    /// Toute opération sur ce chemin (ou en dessous) renvoie
    /// [`PortError::Io`] avec ce message (ex. « permission denied »).
    Io(String),
    /// Les lectures réussissent, les écritures échouent (disque plein,
    /// système en lecture seule).
    ReadOnly(String),
}

#[derive(Debug, Default)]
struct State {
    nodes: BTreeMap<PathBuf, Node>,
    faults: Vec<(PathBuf, FsFault)>,
    fail_everything: Option<String>,
    uid: u32,
    gid: u32,
}

/// Système de fichiers en mémoire : implémente [`FileSystem`], enregistre
/// chaque appel ([`MemFs::calls`]) et accepte des pannes par chemin
/// ([`MemFs::fail`]) ou globales ([`MemFs::fail_everything`]).
#[derive(Debug, Default)]
pub struct MemFs {
    state: Mutex<State>,
    calls: CallLog<FsCall>,
}

impl MemFs {
    /// Arborescence vide.
    pub fn new() -> Self {
        MemFs::default()
    }

    /// Journal des appels.
    pub fn calls(&self) -> &CallLog<FsCall> {
        &self.calls
    }

    /// Chemins lus (`read`, `metadata`, `list_dir`), sans doublon, dans
    /// l'ordre du premier accès.
    pub fn paths_read(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for call in self.calls.all() {
            if !call.is_write() && !out.iter().any(|p| p == call.path()) {
                out.push(call.path().to_path_buf());
            }
        }
        out
    }

    /// Chemins modifiés (`write_atomic`, `remove_file`, `create_dir_all`).
    pub fn paths_written(&self) -> Vec<PathBuf> {
        self.calls
            .filter(FsCall::is_write)
            .into_iter()
            .map(|c| c.path().to_path_buf())
            .collect()
    }

    /// Ajoute un fichier (droits `0644`), en créant ses dossiers parents.
    pub fn insert(&self, path: impl AsRef<Path>, content: impl AsRef<[u8]>) -> &Self {
        self.insert_with_mode(path, content, 0o644)
    }

    /// Ajoute un fichier avec des droits donnés, en créant ses dossiers parents.
    pub fn insert_with_mode(
        &self,
        path: impl AsRef<Path>,
        content: impl AsRef<[u8]>,
        mode: u32,
    ) -> &Self {
        let path = path.as_ref();
        let mut state = lock(&self.state);
        add_parents(&mut state.nodes, path);
        state.nodes.insert(
            path.to_path_buf(),
            Node::File {
                content: content.as_ref().to_vec(),
                mode,
            },
        );
        self
    }

    /// Ajoute un dossier vide (et ses parents).
    pub fn insert_dir(&self, path: impl AsRef<Path>) -> &Self {
        let path = path.as_ref();
        let mut state = lock(&self.state);
        add_parents(&mut state.nodes, path);
        state
            .nodes
            .insert(path.to_path_buf(), Node::Dir { mode: 0o755 });
        self
    }

    /// Ajoute un lien symbolique (et les dossiers parents).
    pub fn insert_symlink(&self, path: impl AsRef<Path>, target: impl Into<PathBuf>) -> &Self {
        let path = path.as_ref();
        let mut state = lock(&self.state);
        add_parents(&mut state.nodes, path);
        state.nodes.insert(
            path.to_path_buf(),
            Node::Symlink {
                target: target.into(),
            },
        );
        self
    }

    /// Supprime une entrée (et tout ce qui est en dessous), sans passer par le
    /// port ni le journal.
    pub fn remove(&self, path: impl AsRef<Path>) -> &Self {
        let path = path.as_ref();
        lock(&self.state)
            .nodes
            .retain(|p, _| !(p == path || p.starts_with(path)));
        self
    }

    /// Contenu d'un fichier, sans passer par le port ni le journal.
    pub fn get(&self, path: impl AsRef<Path>) -> Option<Vec<u8>> {
        match lock(&self.state).nodes.get(path.as_ref()) {
            Some(Node::File { content, .. }) => Some(content.clone()),
            _ => None,
        }
    }

    /// Contenu d'un fichier en texte (UTF-8 avec remplacement).
    pub fn get_string(&self, path: impl AsRef<Path>) -> Option<String> {
        self.get(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// Droits d'une entrée.
    pub fn mode(&self, path: impl AsRef<Path>) -> Option<u32> {
        match lock(&self.state).nodes.get(path.as_ref())? {
            Node::File { mode, .. } | Node::Dir { mode } => Some(*mode),
            Node::Symlink { .. } => Some(0o777),
        }
    }

    /// Tous les fichiers ordinaires et leur contenu (copie).
    pub fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        lock(&self.state)
            .nodes
            .iter()
            .filter_map(|(p, n)| match n {
                Node::File { content, .. } => Some((p.clone(), content.clone())),
                _ => None,
            })
            .collect()
    }

    /// Fichiers ordinaires situés sous `dir`, avec leur chemin relatif à `dir`.
    pub fn files_under(&self, dir: impl AsRef<Path>) -> BTreeMap<String, Vec<u8>> {
        let dir = dir.as_ref();
        self.files()
            .into_iter()
            .filter_map(|(p, c)| {
                p.strip_prefix(dir)
                    .ok()
                    .map(|rel| (rel.to_string_lossy().into_owned(), c))
            })
            .collect()
    }

    /// Copie indépendante de l'arborescence (sans pannes ni journal).
    pub fn duplicate(&self) -> MemFs {
        let state = lock(&self.state);
        MemFs {
            state: Mutex::new(State {
                nodes: state.nodes.clone(),
                faults: Vec::new(),
                fail_everything: None,
                uid: state.uid,
                gid: state.gid,
            }),
            calls: CallLog::new(),
        }
    }

    /// Propriétaire rapporté par `metadata` (défaut `0:0`).
    pub fn set_owner(&self, uid: u32, gid: u32) -> &Self {
        let mut state = lock(&self.state);
        state.uid = uid;
        state.gid = gid;
        self
    }

    /// Injecte une panne sur `path` et tout ce qui est en dessous.
    pub fn fail(&self, path: impl Into<PathBuf>, fault: FsFault) -> &Self {
        lock(&self.state).faults.push((path.into(), fault));
        self
    }

    /// Raccourci : toute opération sur `path` échoue avec « permission denied ».
    pub fn deny(&self, path: impl Into<PathBuf>) -> &Self {
        self.fail(path, FsFault::Io("permission denied".into()))
    }

    /// Toute opération échoue (disque illisible).
    pub fn fail_everything(&self, message: impl Into<String>) -> &Self {
        lock(&self.state).fail_everything = Some(message.into());
        self
    }

    /// Retire toutes les pannes.
    pub fn heal(&self) -> &Self {
        let mut state = lock(&self.state);
        state.faults.clear();
        state.fail_everything = None;
        self
    }

    fn check(&self, path: &Path, writing: bool) -> Result<(), PortError> {
        let state = lock(&self.state);
        if let Some(message) = &state.fail_everything {
            return Err(io(path, message));
        }
        for (prefix, fault) in &state.faults {
            if path == prefix || path.starts_with(prefix) {
                match fault {
                    FsFault::Io(message) => return Err(io(path, message)),
                    FsFault::ReadOnly(message) if writing => return Err(io(path, message)),
                    FsFault::ReadOnly(_) => {}
                }
            }
        }
        Ok(())
    }
}

fn io(path: &Path, message: &str) -> PortError {
    PortError::Io {
        path: path.to_path_buf(),
        message: message.to_owned(),
    }
}

fn add_parents(nodes: &mut BTreeMap<PathBuf, Node>, path: &Path) {
    for ancestor in path.ancestors().skip(1) {
        if ancestor.as_os_str().is_empty() {
            break;
        }
        nodes
            .entry(ancestor.to_path_buf())
            .or_insert(Node::Dir { mode: 0o755 });
    }
}

/// Le dossier parent existe-t-il (en mémoire) ? La racine existe toujours.
fn parent_exists(nodes: &BTreeMap<PathBuf, Node>, path: &Path) -> Result<bool, PortError> {
    match path.parent() {
        None => Ok(true),
        Some(parent) if parent.as_os_str().is_empty() || parent == Path::new("/") => Ok(true),
        Some(parent) => match nodes.get(parent) {
            Some(Node::Dir { .. }) => Ok(true),
            Some(Node::Symlink { .. }) => Err(io(path, "refusing to follow a symbolic link")),
            Some(Node::File { .. }) => Err(io(path, "not a directory")),
            None => Ok(false),
        },
    }
}

impl FileSystem for MemFs {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, PortError> {
        self.calls.record(FsCall::Read(path.to_path_buf()));
        self.check(path, false)?;
        let state = lock(&self.state);
        let mut current = path.to_path_buf();
        // Côté interface, les lectures suivent les liens (au plus 8 sauts).
        for _ in 0..8 {
            match state.nodes.get(&current) {
                None => return Ok(None),
                Some(Node::File { content, .. }) => return Ok(Some(content.clone())),
                Some(Node::Dir { .. }) => return Err(io(path, "not a regular file")),
                Some(Node::Symlink { target }) => current = target.clone(),
            }
        }
        Err(io(path, "too many levels of symbolic links"))
    }

    fn metadata(&self, path: &Path) -> Result<Option<FileInfo>, PortError> {
        self.calls.record(FsCall::Metadata(path.to_path_buf()));
        self.check(path, false)?;
        let state = lock(&self.state);
        Ok(state.nodes.get(path).map(|node| {
            let (kind, mode, len) = match node {
                Node::File { content, mode } => (FileKind::File, *mode, content.len() as u64),
                Node::Dir { mode } => (FileKind::Dir, *mode, 0),
                Node::Symlink { target } => {
                    (FileKind::Symlink, 0o777, target.as_os_str().len() as u64)
                }
            };
            FileInfo {
                kind,
                mode,
                uid: state.uid,
                gid: state.gid,
                len,
            }
        }))
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<String>, PortError> {
        self.calls.record(FsCall::ListDir(path.to_path_buf()));
        self.check(path, false)?;
        let state = lock(&self.state);
        match state.nodes.get(path) {
            Some(Node::Dir { .. }) => {}
            Some(_) => return Err(io(path, "not a directory")),
            None => return Err(io(path, "directory does not exist")),
        }
        let mut names: Vec<String> = state
            .nodes
            .keys()
            .filter(|p| p.parent() == Some(path))
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        names.sort();
        Ok(names)
    }

    fn write_atomic(&self, path: &Path, contents: &[u8], mode: u32) -> Result<(), PortError> {
        self.calls.record(FsCall::Write {
            path: path.to_path_buf(),
            mode,
            len: contents.len(),
        });
        self.check(path, true)?;
        let mut state = lock(&self.state);
        if !parent_exists(&state.nodes, path)? {
            return Err(io(path, "parent directory does not exist"));
        }
        match state.nodes.get(path) {
            Some(Node::Symlink { .. }) => {
                return Err(io(path, "refusing to write through a symbolic link"))
            }
            Some(Node::Dir { .. }) => return Err(io(path, "destination is not a regular file")),
            _ => {}
        }
        state.nodes.insert(
            path.to_path_buf(),
            Node::File {
                content: contents.to_vec(),
                mode,
            },
        );
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.calls.record(FsCall::Remove(path.to_path_buf()));
        self.check(path, true)?;
        let mut state = lock(&self.state);
        match state.nodes.get(path) {
            Some(Node::Dir { .. }) => Err(io(path, "is a directory")),
            Some(_) => {
                state.nodes.remove(path);
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn create_dir_all(&self, path: &Path, mode: u32) -> Result<(), PortError> {
        self.calls.record(FsCall::CreateDir(path.to_path_buf()));
        self.check(path, true)?;
        let mut state = lock(&self.state);
        for ancestor in path.ancestors() {
            match state.nodes.get(ancestor) {
                Some(Node::File { .. }) => return Err(io(path, "not a directory")),
                Some(Node::Symlink { .. }) => {
                    return Err(io(path, "refusing to follow a symbolic link"))
                }
                _ => {}
            }
        }
        let mut missing: Vec<PathBuf> = path
            .ancestors()
            .filter(|a| !a.as_os_str().is_empty() && *a != Path::new("/"))
            .filter(|a| !state.nodes.contains_key(*a))
            .map(Path::to_path_buf)
            .collect();
        missing.reverse();
        for dir in missing {
            state.nodes.insert(dir, Node::Dir { mode });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_is_none_but_faults_are_errors() {
        let fs = MemFs::new();
        fs.insert("/r/etc/nixos/a.nix", "{ }");
        assert_eq!(
            fs.read(Path::new("/r/etc/nixos/a.nix")).unwrap(),
            Some(b"{ }".to_vec())
        );
        assert_eq!(fs.read(Path::new("/r/missing/dir/x")).unwrap(), None);
        fs.deny("/r/etc/nixos");
        assert!(matches!(
            fs.read(Path::new("/r/etc/nixos/a.nix")),
            Err(PortError::Io { .. })
        ));
        assert!(matches!(
            fs.read(Path::new("/r/etc/nixos/absent.nix")),
            Err(PortError::Io { .. })
        ));
        fs.heal();
        assert!(fs.read(Path::new("/r/etc/nixos/a.nix")).is_ok());
        fs.fail_everything("disk on fire");
        assert!(fs.read(Path::new("/r/other")).is_err());
    }

    #[test]
    fn read_only_fault_allows_reads() {
        let fs = MemFs::new();
        fs.insert("/r/f", "x");
        fs.fail("/r", FsFault::ReadOnly("read-only file system".into()));
        assert!(fs.read(Path::new("/r/f")).is_ok());
        assert!(fs.write_atomic(Path::new("/r/f"), b"y", 0o644).is_err());
        assert_eq!(fs.get_string("/r/f").as_deref(), Some("x"));
    }

    #[test]
    fn writes_follow_the_real_adapter_rules() {
        let fs = MemFs::new();
        assert!(fs
            .write_atomic(Path::new("/r/missing/f"), b"x", 0o644)
            .is_err());
        fs.create_dir_all(Path::new("/r/dir/sub"), 0o750).unwrap();
        assert_eq!(fs.mode("/r/dir"), Some(0o750));
        fs.write_atomic(Path::new("/r/dir/sub/f"), b"x", 0o600)
            .unwrap();
        assert_eq!(fs.mode("/r/dir/sub/f"), Some(0o600));
        fs.insert_symlink("/r/link", "/r/dir/sub/f");
        assert_eq!(fs.read(Path::new("/r/link")).unwrap(), Some(b"x".to_vec()));
        assert!(fs.write_atomic(Path::new("/r/link"), b"y", 0o644).is_err());
        assert!(fs
            .write_atomic(Path::new("/r/link/z"), b"y", 0o644)
            .is_err());
        fs.remove_file(Path::new("/r/absent")).unwrap();
        fs.remove_file(Path::new("/r/dir/sub/f")).unwrap();
        assert_eq!(fs.get("/r/dir/sub/f"), None);
        assert!(fs.remove_file(Path::new("/r/dir")).is_err());
    }

    #[test]
    fn list_and_metadata() {
        let fs = MemFs::new();
        fs.insert("/r/d/b", "1")
            .insert("/r/d/a", "22")
            .insert_dir("/r/d/c");
        assert_eq!(fs.list_dir(Path::new("/r/d")).unwrap(), ["a", "b", "c"]);
        assert!(fs.list_dir(Path::new("/r/nope")).is_err());
        assert!(fs.list_dir(Path::new("/r/d/a")).is_err());
        fs.set_owner(1000, 100);
        let info = fs.metadata(Path::new("/r/d/a")).unwrap().unwrap();
        assert_eq!((info.kind, info.len, info.uid), (FileKind::File, 2, 1000));
        assert_eq!(
            fs.metadata(Path::new("/r/d")).unwrap().unwrap().kind,
            FileKind::Dir
        );
        assert_eq!(fs.metadata(Path::new("/r/zz")).unwrap(), None);
    }

    #[test]
    fn records_calls() {
        let fs = MemFs::new();
        fs.insert("/r/a", "x");
        let _ = fs.read(Path::new("/r/a"));
        let _ = fs.read(Path::new("/r/a"));
        let _ = fs.metadata(Path::new("/r/b"));
        fs.create_dir_all(Path::new("/r/c"), 0o755).unwrap();
        assert_eq!(
            fs.paths_read(),
            [PathBuf::from("/r/a"), PathBuf::from("/r/b")]
        );
        assert_eq!(fs.paths_written(), [PathBuf::from("/r/c")]);
        assert_eq!(fs.calls().len(), 4);
        let copy = fs.duplicate();
        assert!(copy.calls().is_empty());
        assert_eq!(copy.files(), fs.files());
        assert_eq!(fs.files_under("/r").keys().collect::<Vec<_>>(), ["a"]);
    }
}
