//! Lecture des fichiers du panneau, exécutée dans la `LoadJob` (hors du
//! thread GTK), à travers les ports `FileSystem` et `SystemUsers` (§4.3), et
//! données factices du mode `--demo`.
//!
//! Le panneau ne gère aucun fichier de `GLF-Apps/` : il lit `customized.nix` et
//! `glf-customizer-state.nix` de `/etc/nixos` (formats inchangés, §5.1), le
//! catalogue du mode avancé publié par glf-os, `/etc/passwd`, `/etc/group` et
//! la liste des comptes déclarés à NixOS. `configuration.nix` n'est jamais lu
//! pour écrire.

use std::path::PathBuf;

use glfos_core::contract::{FileSystem, PortError, SystemUsers};
use glfos_core::SystemPaths;
use glfos_customized::accounts::{Accounts, ManagedAccount};
use glfos_customized::state::{render_state, AdvancedPatch, State, StatePatch};
use glfos_customized::writer::{persistent_body, plan_persistent};
use glfos_customized::Catalog;
use glfos_panel_api::{ExpectedFile, NixosPath, PanelError};

use crate::shared::SystemView;

/// `/etc/nixos/customized.nix`.
pub const CUSTOMIZED_FILE: &str = "customized.nix";
/// `/etc/nixos/glf-customizer-state.nix`.
pub const STATE_FILE: &str = "glf-customizer-state.nix";
/// Catalogue du mode avancé, sous `/etc/glf/customizer/`.
pub const ADVANCED_FILE: &str = "advanced.json";
/// Comptes déclarés à NixOS, relatif à la racine.
pub const DECLARED_USERS: &str = "var/lib/nixos/declarative-users";

/// Un fichier de `/etc/nixos` tel que lu : contenu (`None` si absent), état
/// attendu, chemin réel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFile {
    /// Chemin relatif à `/etc/nixos`.
    pub path: NixosPath,
    /// Chemin réel (messages d'erreur, §5.8).
    pub real_path: PathBuf,
    /// Contenu.
    pub content: Option<Vec<u8>>,
    /// État attendu, à reporter dans les `FileOp`.
    pub expected: ExpectedFile,
}

/// Un fichier en lecture seule hors de `/etc/nixos`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plain {
    /// Chemin réel.
    pub real_path: PathBuf,
    /// Contenu (`None` si absent).
    pub content: Option<Vec<u8>>,
}

/// Tout ce que lit le panneau, en une fois.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// `/etc/glf/customizer/advanced.json`.
    pub advanced: Plain,
    /// `customized.nix`.
    pub customized: ReadFile,
    /// `glf-customizer-state.nix`.
    pub state: ReadFile,
    /// Comptes et groupes du système.
    pub system: SystemView,
}

fn path(rel: &str) -> Result<NixosPath, PanelError> {
    NixosPath::new(rel).map_err(|e| PanelError::Other(e.to_string()))
}

fn read_error(real_path: &std::path::Path, e: PortError) -> PanelError {
    match e {
        PortError::Io { path, message } => PanelError::Read { path, message },
        other => PanelError::Read {
            path: real_path.to_path_buf(),
            message: other.to_string(),
        },
    }
}

fn read(fs: &dyn FileSystem, paths: &SystemPaths, rel: &str) -> Result<ReadFile, PanelError> {
    let rel = path(rel)?;
    let real_path = paths.nixos_file(&rel);
    let (content, expected) = fs
        .read_expected(&real_path)
        .map_err(|e| read_error(&real_path, e))?;
    Ok(ReadFile {
        path: rel,
        real_path,
        content,
        expected,
    })
}

/// Lit les fichiers du panneau. Une erreur de lecture est une erreur (le
/// panneau passera en `Degraded`), jamais un fichier ou une liste « vide ».
pub fn read_snapshot(
    fs: &dyn FileSystem,
    paths: &SystemPaths,
    users: &dyn SystemUsers,
) -> Result<Snapshot, PanelError> {
    let advanced_path = paths.glf_customizer_catalog_dir.join(ADVANCED_FILE);
    let advanced = Plain {
        content: fs
            .read(&advanced_path)
            .map_err(|e| read_error(&advanced_path, e))?,
        real_path: advanced_path,
    };
    let declared_path = paths.root.join(DECLARED_USERS);
    // Liste absente : aucun compte n'est « déclaré », les groupes
    // des comptes existants restent verrouillés.
    let declared = fs
        .read(&declared_path)
        .map_err(|e| read_error(&declared_path, e))?
        .map(|bytes| SystemView::parse_declared(&String::from_utf8_lossy(&bytes)));
    let system = SystemView {
        users: users.users().map_err(|e| read_error(&paths.passwd, e))?,
        groups: users.groups().map_err(|e| read_error(&paths.group, e))?,
        declared,
        current_uid: users
            .current_user()
            .map_err(|e| read_error(&paths.passwd, e))?
            .uid,
    };
    Ok(Snapshot {
        advanced,
        customized: read(fs, paths, CUSTOMIZED_FILE)?,
        state: read(fs, paths, STATE_FILE)?,
        system,
    })
}

fn present(paths: &SystemPaths, rel: &str, content: &str) -> Result<ReadFile, PanelError> {
    let rel = path(rel)?;
    Ok(ReadFile {
        real_path: paths.nixos_file(&rel),
        path: rel,
        expected: ExpectedFile::from_content(Some(content.as_bytes())),
        content: Some(content.as_bytes().to_vec()),
    })
}

/// Données factices du mode `--demo` (captures, QA) : un compte courant
/// administrateur défini par la configuration, deux comptes créés ici (dont un
/// au nom complet long et accentué), une liste de groupes courte ; aucun accès
/// au système. Noms et descriptions inventés.
pub fn demo_snapshot(paths: &SystemPaths) -> Result<Snapshot, PanelError> {
    use glfos_core::contract::{UserAccount, UserGroup};
    let account = |name: &str, uid: u32, gecos: &str| UserAccount {
        name: name.into(),
        uid,
        gid: 100,
        gecos: gecos.into(),
        home: PathBuf::from(format!("/home/{name}")),
        shell: PathBuf::from("/run/current-system/sw/bin/bash"),
    };
    let group = |name: &str, gid: u32, members: &[&str]| UserGroup {
        name: name.into(),
        gid,
        members: members.iter().map(|m| (*m).to_owned()).collect(),
    };
    let system = SystemView {
        users: vec![
            account("glfuser", 1000, "GLF User"),
            account("alice", 1001, "Alice Example"),
            account(
                "zoe",
                1002,
                "Zoé Müller-Lefèvre de la Vallée-Poussin Saint-Exupéry-Montmorency",
            ),
        ],
        groups: vec![
            group("wheel", 1, &["glfuser", "alice"]),
            group("users", 100, &[]),
            group("audio", 27, &["glfuser"]),
            group("video", 26, &["glfuser", "alice"]),
            group("render", 303, &[]),
            group("docker", 131, &[]),
            group("networkmanager", 57, &["glfuser"]),
        ],
        declared: Some(
            ["glfuser", "alice", "zoe"]
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
        ),
        current_uid: 1000,
    };
    let mut accounts = Accounts::default();
    accounts.managed.insert(
        "alice".into(),
        ManagedAccount {
            description: "Alice Example".into(),
            admin: true,
            groups: ["video".to_owned(), "audio".to_owned()].into(),
        },
    );
    accounts.managed.insert(
        "zoe".into(),
        ManagedAccount {
            description: "Zoé Müller-Lefèvre de la Vallée-Poussin Saint-Exupéry-Montmorency".into(),
            admin: false,
            groups: ["render".to_owned()].into(),
        },
    );
    accounts
        .extra_groups
        .insert("glfuser".into(), ["docker".to_owned()].into());
    let body = persistent_body(Some(("networking.hostName", "glf-salon")), &accounts);
    let customized = plan_persistent(None, body.as_deref())
        .ok()
        .flatten()
        .and_then(|edit| edit.apply(None))
        .ok_or_else(|| PanelError::Other("demo customized.nix".into()))?;
    let mut state = State::default();
    let catalog = Catalog::parse(r#"{"groups":{},"profiles":{}}"#)
        .map_err(|e| PanelError::Other(format!("internal: {e}")))?;
    StatePatch {
        advanced: Some(AdvancedPatch {
            mode: None,
            remove: vec![],
            set: {
                let mut set = accounts.durable_values();
                set.insert("hostname".into(), "glf-salon".into());
                set
            },
        }),
        ..StatePatch::default()
    }
    .apply(&mut state, &catalog);
    Ok(Snapshot {
        advanced: Plain {
            real_path: paths.glf_customizer_catalog_dir.join(ADVANCED_FILE),
            content: Some(include_bytes!("demo/advanced.json").to_vec()),
        },
        customized: present(paths, CUSTOMIZED_FILE, &customized)?,
        state: present(paths, STATE_FILE, &render_state(&state))?,
        system,
    })
}
