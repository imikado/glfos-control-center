//! Aides communes aux tests du panneau Partages réseau (TEST-12).
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use glfos_panel_api::{FileOp, PanelBackend};
use glfos_panel_network_shares::{backend, Backend};
use glfos_panel_testkit::{apply_ops, NixosTree, TestPorts};

pub const NIX: &str = "customConfig/GLF-Apps/network-shares/samba.nix";
pub const SERVER: &str = "customConfig/GLF-Apps/network-shares/samba-server.nix";
pub const JSON: &str = "customConfig/GLF-Apps/network-shares/settings.json";
pub const LEGACY_CLIENT: &str = "customConfig/samba.nix";
pub const LEGACY_SETUP: &str = "customConfig/samba_setup.nix";
pub const LEGACY_SERVER: &str = "customConfig/samba-server.nix";

/// Valeur témoin : ne doit apparaître dans aucune sortie du panneau.
pub const SENTINEL: &str = "T3m0in-S3cr3t-Zx9!";

/// Charge le panneau sur une arborescence simulée.
pub fn load_with(t: &TestPorts) -> Backend {
    let mut b = backend(&t.ports());
    let data = b.load_job()().expect("lecture");
    b.on_loaded(data).unwrap();
    b
}

pub fn load(tree: &NixosTree) -> Backend {
    load_with(&TestPorts::with_tree(tree))
}

/// Écrit la contribution du panneau dans l'arborescence.
pub fn apply(tree: &NixosTree, b: &Backend) -> NixosTree {
    let c = b.contribution().unwrap();
    let mut out = tree.clone();
    apply_ops(&mut out, &c.files).unwrap();
    out
}

/// Arborescence d'une installation avec une ancienne application.
pub fn legacy_tree(client: Option<&str>, setup: Option<&str>, server: Option<&str>) -> NixosTree {
    let mut t = NixosTree::fresh_install();
    for (rel, corpus) in [
        (LEGACY_CLIENT, client),
        (LEGACY_SETUP, setup),
        (LEGACY_SERVER, server),
    ] {
        if let Some(c) = corpus {
            t = t.with_corpus_file(rel, &format!("samba/{c}.nix")).unwrap();
        }
    }
    t
}

/// Texte écrit par une contribution pour un fichier de nom donné.
pub fn written(files: &[FileOp], suffix: &str) -> Option<String> {
    files.iter().find_map(|op| match op {
        FileOp::Write { path, content, .. } if path.as_str().ends_with(suffix) => {
            Some(content.clone())
        }
        _ => None,
    })
}

// ---------------------------------------------------------------------------
// Système root simulé : vrai dossier temporaire, programmes jamais lancés.
// ---------------------------------------------------------------------------

use std::cell::RefCell;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use glfos_panel_api::{ActionError, CommandOutput, RootSystem};
use glfos_panel_testkit::Sandbox;

/// Un appel de programme enregistré (jamais exécuté).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub stdin: Option<Vec<u8>>,
}

/// `RootSystem` qui écrit sous un dossier temporaire (droits réels, vérifiables)
/// et enregistre les programmes demandés sans les lancer. Ni `smbpasswd` ni
/// aucun autre programme du système n'est appelé.
pub struct DirRoot {
    pub sandbox: Sandbox,
    pub calls: RefCell<Vec<Call>>,
    /// Code de sortie rendu pour tout programme.
    pub status: i32,
}

impl DirRoot {
    pub fn new() -> Self {
        DirRoot {
            sandbox: Sandbox::new().unwrap(),
            calls: RefCell::new(Vec::new()),
            status: 0,
        }
    }

    pub fn real(&self, path: &str) -> PathBuf {
        self.resolve(Path::new(path))
    }

    pub fn mode(&self, path: &str) -> u32 {
        std::fs::metadata(self.real(path))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    }

    pub fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.real(path)).ok()
    }

    /// Tous les fichiers créés sous la racine, avec leur contenu.
    pub fn all_files(&self) -> Vec<(PathBuf, String)> {
        fn walk(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let p = entry.unwrap().path();
                if p.is_dir() {
                    walk(&p, out);
                } else {
                    out.push((p.clone(), std::fs::read_to_string(&p).unwrap_or_default()));
                }
            }
        }
        let mut out = Vec::new();
        walk(self.sandbox.root(), &mut out);
        out
    }
}

impl RootSystem for DirRoot {
    fn dry_run(&self) -> bool {
        false
    }

    fn read_file(&self, path: &Path) -> Result<Option<Vec<u8>>, ActionError> {
        Ok(std::fs::read(self.resolve(path)).ok())
    }

    fn write_file(
        &self,
        path: &Path,
        contents: &[u8],
        mode: u32,
        _owner: Option<(u32, u32)>,
    ) -> Result<(), ActionError> {
        let real = self.resolve(path);
        let io = |e: std::io::Error| ActionError::Other(e.to_string());
        if let Some(parent) = real.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        std::fs::write(&real, contents).map_err(io)?;
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(mode)).map_err(io)
    }

    fn remove_file(&self, path: &Path) -> Result<(), ActionError> {
        match std::fs::remove_file(self.resolve(path)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(ActionError::Other(e.to_string())),
        }
    }

    fn create_dir_all(&self, path: &Path, mode: u32) -> Result<(), ActionError> {
        let real = self.resolve(path);
        let io = |e: std::io::Error| ActionError::Other(e.to_string());
        std::fs::create_dir_all(&real).map_err(io)?;
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(mode)).map_err(io)
    }

    fn run(
        &self,
        program: &Path,
        args: &[OsString],
        stdin: Option<&[u8]>,
    ) -> Result<CommandOutput, ActionError> {
        self.calls.borrow_mut().push(Call {
            program: program.to_path_buf(),
            args: args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect(),
            stdin: stdin.map(<[u8]>::to_vec),
        });
        Ok(CommandOutput {
            status: Some(self.status),
            stdout: Vec::new(),
            stderr: b"fake".to_vec(),
        })
    }

    fn resolve(&self, path: &Path) -> PathBuf {
        self.sandbox
            .root()
            .join(path.strip_prefix("/").unwrap_or(path))
    }
}

impl DirRoot {
    /// Pose un fichier dans le système simulé (préparation d'un test).
    pub fn write_file_for_test(&self, path: &str, content: &str) {
        self.write_file(Path::new(path), content.as_bytes(), 0o644, None)
            .unwrap();
    }
}
