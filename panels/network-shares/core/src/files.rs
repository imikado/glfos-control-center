//! Lecture des fichiers du panneau, exécutée dans la `LoadJob` (hors du
//! thread GTK), à travers les ports, et données factices du mode `--demo`.

use std::path::{Path, PathBuf};

use glfos_core::contract::{FileSystem, PortError, Ports};
use glfos_core::SystemPaths;
use glfos_panel_api::{ExpectedFile, NixosPath, PanelError};

use crate::credentials::infrastructure::list_files;
use crate::local::domain::{Access, LocalShare};
use crate::nix::{self, CLIENT_FILE, SERVER_FILE, SETTINGS_FILE};
use crate::remote::domain::{MountBehavior, RemoteShare};
use crate::shared::{
    SambaUser, CREDENTIALS_DIR, DEFAULT_NIX, LEGACY_CLIENT, LEGACY_IMPORTS, LEGACY_SERVER,
    LEGACY_SETUP,
};
use crate::{Features, DESCRIPTOR};

/// Un fichier tel que lu : contenu (`None` si absent), état attendu, chemin réel.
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

impl ReadFile {
    /// Contenu en texte.
    pub fn text(&self) -> Option<String> {
        self.content
            .as_deref()
            .map(|b| String::from_utf8_lossy(b).into_owned())
    }
}

/// Tout ce que lit le panneau, en une fois.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// `GLF-Apps/network-shares/settings.json`.
    pub settings: ReadFile,
    /// `GLF-Apps/network-shares/samba.nix`.
    pub client: ReadFile,
    /// `GLF-Apps/network-shares/samba-server.nix`.
    pub server: ReadFile,
    /// `customConfig/samba.nix` de l'ancienne application.
    pub legacy_client: ReadFile,
    /// `customConfig/samba_setup.nix`.
    pub legacy_setup: ReadFile,
    /// `customConfig/samba-server.nix`.
    pub legacy_server: ReadFile,
    /// `customConfig/default.nix`, lu seulement si un ancien fichier existe.
    pub default_nix: Option<ReadFile>,
    /// Signets GTK de l'utilisateur (`file://… libellé`), pour reprendre les
    /// libellés de l'ancienne application (qui ne les gardait pas dans Nix).
    pub legacy_bookmarks: Vec<String>,
    /// Noms des comptes du système.
    pub accounts: Vec<String>,
    /// Comptes humains `(nom, uid)` et groupes `(nom, gid)`, pour les listes de choix.
    pub users: Vec<(String, u32)>,
    /// Groupes du système.
    pub groups: Vec<(String, u32)>,
    /// Fichiers d'identifiants existants.
    pub credentials_files: Vec<String>,
    /// Échecs des opérations côté utilisateur faites pendant ce chargement.
    pub user_failures: Vec<String>,
}

pub(crate) fn path(rel: &str) -> Result<NixosPath, PanelError> {
    NixosPath::new(rel).map_err(|e| PanelError::Other(e.to_string()))
}

fn managed(name: &str) -> Result<NixosPath, PanelError> {
    path(&format!("{}/{name}", DESCRIPTOR.glf_apps_dir()))
}

fn read(fs: &dyn FileSystem, paths: &SystemPaths, rel: NixosPath) -> Result<ReadFile, PanelError> {
    let real_path = paths.nixos_file(&rel);
    let (content, expected) = fs.read_expected(&real_path).map_err(|e| match e {
        PortError::Io { path, message } => PanelError::Read { path, message },
        other => PanelError::Read {
            path: real_path.clone(),
            message: other.to_string(),
        },
    })?;
    Ok(ReadFile {
        path: rel,
        real_path,
        content,
        expected,
    })
}

/// Lit les fichiers du panneau. Une erreur de lecture est une erreur (le
/// panneau passera en `Degraded`), jamais un fichier « absent ». Les
/// informations annexes (comptes, signets) sont facultatives ; la liste des
/// fichiers d'identifiants ne l'est pas (dossier lisible, fichiers en 0600).
pub fn read_snapshot(ports: &Ports) -> Result<Snapshot, PanelError> {
    let (fs, paths) = (ports.fs.as_ref(), &ports.paths);
    let legacy_client = read(fs, paths, path(LEGACY_CLIENT)?)?;
    let legacy_setup = read(fs, paths, path(LEGACY_SETUP)?)?;
    let legacy_server = read(fs, paths, path(LEGACY_SERVER)?)?;
    let any_legacy = [&legacy_client, &legacy_setup, &legacy_server]
        .iter()
        .any(|f| f.content.is_some());
    let default_nix = if any_legacy {
        Some(read(fs, paths, path(DEFAULT_NIX)?)?)
    } else {
        None
    };
    // Comptes et groupes illisibles : la verification "nom deja pris" serait
    // permissive sans le dire (BUG-TEST-12-002), donc `Degraded`.
    let port_error = |what: &str, e: PortError| PanelError::Read {
        path: PathBuf::from(what),
        message: e.to_string(),
    };
    let accounts = ports
        .users
        .users()
        .map_err(|e| port_error("/etc/passwd", e))?;
    let groups = ports
        .users
        .groups()
        .map_err(|e| port_error("/etc/group", e))?;
    let legacy_bookmarks = match (any_legacy, ports.users.current_user()) {
        (true, Ok(me)) => {
            // Absent : pas de libelles. Illisible : `Degraded` (BUG-TEST-12-002).
            let bookmarks = me.home.join(".config/gtk-3.0/bookmarks");
            fs.read(&bookmarks)
                .map_err(|e| PanelError::Read {
                    path: bookmarks.clone(),
                    message: e.to_string(),
                })?
                .map(|b| {
                    String::from_utf8_lossy(&b)
                        .lines()
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        }
        _ => Vec::new(),
    };
    let creds_dir = paths.resolve(Path::new(CREDENTIALS_DIR));
    Ok(Snapshot {
        settings: read(fs, paths, managed(SETTINGS_FILE)?)?,
        client: read(fs, paths, managed(CLIENT_FILE)?)?,
        server: read(fs, paths, managed(SERVER_FILE)?)?,
        legacy_client,
        legacy_setup,
        legacy_server,
        default_nix,
        legacy_bookmarks,
        accounts: accounts.iter().map(|a| a.name.clone()).collect(),
        users: accounts
            .iter()
            .filter(|a| a.is_human())
            .map(|a| (a.name.clone(), a.uid))
            .collect(),
        groups: groups.iter().map(|g| (g.name.clone(), g.gid)).collect(),
        credentials_files: list_files(fs, &creds_dir).map_err(|message| PanelError::Read {
            path: creds_dir.clone(),
            message,
        })?,
        user_failures: Vec::new(),
    })
}

fn present(paths: &SystemPaths, rel: NixosPath, content: &str) -> ReadFile {
    ReadFile {
        real_path: paths.nixos_file(&rel),
        path: rel,
        expected: ExpectedFile::from_content(Some(content.as_bytes())),
        content: Some(content.as_bytes().to_vec()),
    }
}

/// Fichier absent.
pub(crate) fn absent(paths: &SystemPaths, rel: NixosPath) -> ReadFile {
    ReadFile {
        real_path: paths.nixos_file(&rel),
        path: rel,
        content: None,
        expected: ExpectedFile::Absent,
    }
}

fn demo_remote() -> Vec<RemoteShare> {
    let mut nas = RemoteShare::new("/media/nas-salon", "NAS du salon", "//192.0.2.10/Photos");
    nas.credentials = "/etc/samba/credentials/nas".into();
    nas.uid = Some(1000);
    nas.gid = Some(100);
    nas.behavior = MountBehavior::Boot;
    nas.show_on_desktop = true;
    let mut long = RemoteShare::new(
        "/media/médiathèque/archives-familiales-très-longues",
        "Médiathèque (é à ç) : archives familiales de toutes les années",
        "//192.0.2.11/Musique é",
    );
    long.extra_options = vec!["vers=3.0".into()];
    let guest = RemoteShare::new("/media/public", "Public", "//192.0.2.12/public");
    vec![nas, long, guest]
}

fn demo_local() -> Vec<LocalShare> {
    let mut public = LocalShare::new("Public", "/srv/public", Access::Guest);
    public.comment = "Accès invité".into();
    public.force_user = "glfuser".into();
    let family = LocalShare::new(
        "Famille",
        "/home/glfuser/Partage",
        Access::Users {
            users: vec!["glfuser".into(), "alice".into()],
        },
    );
    let mut games = LocalShare::new(
        "Jeux",
        "/srv/jeux",
        Access::Dedicated {
            account: SambaUser::new("jeux-share").unwrap_or_else(|_| unreachable_user()),
        },
    );
    games.read_only = false;
    games.force_user = "glfuser".into();
    vec![public, family, games]
}

#[allow(clippy::expect_used)]
fn unreachable_user() -> SambaUser {
    // Invariant : "jeux-share" est un nom valide (test `demo_snapshot_is_consistent…`).
    SambaUser::new("jeux").expect("static account name")
}

/// Données factices du mode `--demo` : aucun accès au système.
pub fn demo_snapshot(paths: &SystemPaths) -> Result<Snapshot, PanelError> {
    let mut features = Features::default();
    features.remote.replace_loaded(demo_remote());
    features.local.replace_loaded(demo_local());
    let (client, server) = nix::generate_nix(&features).map_err(PanelError::Other)?;
    let json =
        nix::encode_settings(&features, &client, server.as_deref()).map_err(PanelError::Other)?;
    Ok(Snapshot {
        settings: present(paths, managed(SETTINGS_FILE)?, &json),
        client: present(paths, managed(CLIENT_FILE)?, &client),
        server: match &server {
            Some(text) => present(paths, managed(SERVER_FILE)?, text),
            None => absent(paths, managed(SERVER_FILE)?),
        },
        legacy_client: absent(paths, path(LEGACY_CLIENT)?),
        legacy_setup: absent(paths, path(LEGACY_SETUP)?),
        legacy_server: absent(paths, path(LEGACY_SERVER)?),
        default_nix: None,
        legacy_bookmarks: vec![],
        accounts: vec!["glfuser".into(), "alice".into(), "jeux-share".into()],
        users: vec![("alice".into(), 1001), ("glfuser".into(), 1000)],
        groups: vec![("users".into(), 100), ("wheel".into(), 1)],
        credentials_files: vec!["nas".into(), "smb-credentials".into()],
        user_failures: vec![],
    })
}

/// Imports de l'ancienne application, à retirer de `customConfig/default.nix`.
pub fn legacy_imports() -> &'static [&'static str] {
    &LEGACY_IMPORTS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_snapshot_is_consistent_with_its_fingerprints() {
        let paths = SystemPaths::under_root("/nonexistent");
        let snapshot = demo_snapshot(&paths).unwrap();
        let file = nix::decode_settings(snapshot.settings.content.as_deref().unwrap()).unwrap();
        assert_eq!(
            file.check(CLIENT_FILE, snapshot.client.content.as_deref()),
            glfos_nix::FingerprintCheck::Unchanged
        );
        assert_eq!(
            file.check(SERVER_FILE, snapshot.server.content.as_deref()),
            glfos_nix::FingerprintCheck::Unchanged
        );
        assert!(snapshot.legacy_client.content.is_none());
    }
}
