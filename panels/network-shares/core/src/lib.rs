//! Panneau « Network Shares » (`network-shares`, groupe `network`) : métier, sans GTK.
//!
//! Ce fichier **assemble** les fonctionnalités du panneau (§4.8) et
//! implémente `PanelBackend` en leur déléguant ; il ne contient pas de
//! logique métier propre.
//!
//! - `remote`, `local`, `credentials`, `discovery`, `bookmarks`,
//!   `requirements` : les fonctionnalités (`domain/`, `infrastructure/`) ;
//! - `shared` : comptes Samba, règles des fichiers d'identifiants ;
//! - `files` : lecture des fichiers, dans la `LoadJob` ;
//! - `nix` : `settings.json` ↔ `samba.nix` + `samba-server.nix` ;
//! - `migration` : reprise des fichiers de glfos-nix-samba (version 0) ;
//! - `privileged` : actions root (comptes Samba, fichier d'identifiants).

pub mod bookmarks;
pub mod credentials;
pub mod discovery;
pub mod files;
pub mod local;
pub mod migration;
pub mod nix;
pub mod privileged;
pub mod remote;
pub mod requirements;
pub mod shared;

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

use glfos_core::contract::{Ports, RunMode};
use glfos_nix::FingerprintCheck;
use glfos_panel_api::{
    Availability, ChangeDescription, ChangeKind, Contribution, FileOp, Issue, LoadJob, Loaded,
    Migration, PanelBackend, PanelDescriptor, PanelError, PanelGroup, PrivilegedHandler,
    RebuildMode, Secret, Severity, ValidationError,
};
use secrecy::{ExposeSecret, SecretString};

use credentials::domain::{CredentialsError, CredentialsRequest, CredentialsStore};
use credentials::infrastructure::{HelperCredentialsStore, MemoryCredentialsStore};
use discovery::domain::{HostBrowser, ListError, SambaHost, ShareLister};
use discovery::infrastructure::{DemoBrowser, DemoLister, MdnsBrowser, SmbclientLister};
use files::{ReadFile, Snapshot};
use local::domain::LocalShare;
use migration::LegacySambaMigration;
use nix::{SettingsError, CLIENT_FILE, SERVER_FILE};
use privileged::{NetworkSharesHandler, SambaAction};
use remote::domain::RemoteShare;
use shared::SambaUser;

/// Descripteur du panneau (§4.3). Titre et mots-clés sont des msgids
/// gettext, en anglais (§8.4).
pub static DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "network-shares",
    title: "Network Shares",
    icon_name: "folder-remote-symbolic",
    group: PanelGroup::Network,
    order: 600,
    keywords: &[
        "network-shares",
        "samba",
        "smb",
        "cifs",
        "share",
        "mount",
        "nas",
    ],
    managed_files: &[nix::SETTINGS_FILE, CLIENT_FILE, SERVER_FILE],
    legacy_files: &[
        shared::LEGACY_CLIENT,
        shared::LEGACY_SETUP,
        shared::LEGACY_SERVER,
    ],
    data_version: 1,
};

/// Convention du registre : descripteur statique.
pub fn descriptor() -> &'static PanelDescriptor {
    &DESCRIPTOR
}

/// Convention du registre : type concret du backend.
pub type Backend = NetworkSharesBackend;

/// Convention du registre : construction du backend avec les ports partagés.
pub fn backend(ports: &Ports) -> Backend {
    NetworkSharesBackend::new(ports.clone())
}

/// Convention du registre : handler des actions root.
pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>> {
    Some(Box::new(NetworkSharesHandler))
}

/// Une fonctionnalité à état, vue par l'assemblage (§4.8). Chaque
/// fonctionnalité a sa section dans `settings.json`, du nom de son module.
pub trait Feature {
    /// Nom de la fonctionnalité, et de sa section dans `settings.json`.
    fn name(&self) -> &'static str;
    /// Charge la section (`None` : absente, valeurs par défaut).
    fn load(&mut self, section: Option<&serde_json::Value>) -> Result<(), String>;
    /// Oublie l'état chargé (panneau non chargé ou `Degraded`).
    fn unload(&mut self);
    /// Section à écrire, d'après l'état courant.
    fn save(&self) -> Result<serde_json::Value, String>;
    /// Des modifications attendent d'être appliquées.
    fn has_pending_changes(&self) -> bool;
    /// Résumé lisible de ces modifications.
    fn pending_summary(&self) -> Vec<ChangeDescription>;
    /// Erreurs de validation de l'état courant.
    fn validate(&self) -> Vec<ValidationError>;
    /// Revient à l'état chargé.
    fn discard(&mut self);
}

/// Les fonctionnalités du panneau, une par champ. `remote` et `local` ont
/// des réglages (section de `settings.json`) ; les autres n'ont qu'un état
/// de session.
#[derive(Debug, Default)]
pub struct Features {
    /// Partages distants.
    pub remote: remote::Remote,
    /// Partages locaux (serveur).
    pub local: local::Local,
    /// Fichiers d'identifiants existants.
    pub credentials: credentials::Credentials,
    /// Prérequis du client.
    pub requirements: requirements::Requirements,
}

impl Features {
    /// Fonctionnalités à réglages, dans l'ordre de déclaration.
    pub fn all(&self) -> Vec<&dyn Feature> {
        vec![&self.remote, &self.local]
    }

    /// Fonctionnalités à réglages, modifiables.
    pub fn all_mut(&mut self) -> Vec<&mut dyn Feature> {
        vec![&mut self.remote, &mut self.local]
    }
}

/// Comptes et groupes du système, pour les listes de choix des pages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Directory {
    /// Comptes humains `(nom, uid)`.
    pub users: Vec<(String, u32)>,
    /// Groupes `(nom, gid)`.
    pub groups: Vec<(String, u32)>,
}

#[derive(Debug)]
struct Ready {
    snapshot: Snapshot,
    regenerate: Option<String>,
    issues: Vec<Issue>,
    migration: Option<LegacySambaMigration>,
}

#[derive(Debug)]
enum State {
    NotLoaded,
    Ready(Box<Ready>),
    Degraded(Vec<Issue>),
}

/// Ce que la dernière contribution a demandé, pour faire les signets après
/// une application réussie (§5.7).
#[derive(Debug, Clone)]
struct Submitted {
    settings_json: String,
    before: Vec<bookmarks::domain::Entry>,
    after: Vec<bookmarks::domain::Entry>,
}

/// Backend du panneau `network-shares`.
pub struct NetworkSharesBackend {
    ports: Ports,
    state: State,
    features: Features,
    directory: Directory,
    store: Arc<dyn CredentialsStore>,
    browser: Arc<dyn HostBrowser>,
    lister: Arc<dyn ShareLister>,
    submitted: RefCell<Option<Submitted>>,
}

impl std::fmt::Debug for NetworkSharesBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetworkSharesBackend")
            .field("state", &self.state)
            .field("features", &self.features)
            .finish_non_exhaustive()
    }
}

fn entries(items: &[RemoteShare]) -> Vec<bookmarks::domain::Entry> {
    items
        .iter()
        .map(|s| bookmarks::domain::Entry {
            mount_path: s.mount_path.clone(),
            label: s.label.clone(),
            desktop: s.show_on_desktop,
        })
        .collect()
}

impl NetworkSharesBackend {
    /// Backend non chargé, adaptateurs choisis selon `ports.mode`.
    pub fn new(ports: Ports) -> Self {
        let demo = ports.mode == RunMode::Demo;
        let store: Arc<dyn CredentialsStore> = if demo {
            Arc::new(MemoryCredentialsStore::default())
        } else {
            Arc::new(HelperCredentialsStore::new(
                ports.executor.clone(),
                ports.dry_run,
            ))
        };
        let browser: Arc<dyn HostBrowser> = if demo {
            Arc::new(DemoBrowser)
        } else {
            Arc::new(MdnsBrowser)
        };
        let lister: Arc<dyn ShareLister> = if demo {
            Arc::new(DemoLister)
        } else {
            Arc::new(SmbclientLister::from_env())
        };
        Self::with_adapters(ports, store, browser, lister)
    }

    /// Backend avec des adaptateurs explicites (tests, doublures).
    pub fn with_adapters(
        ports: Ports,
        store: Arc<dyn CredentialsStore>,
        browser: Arc<dyn HostBrowser>,
        lister: Arc<dyn ShareLister>,
    ) -> Self {
        NetworkSharesBackend {
            ports,
            state: State::NotLoaded,
            features: Features::default(),
            directory: Directory::default(),
            store,
            browser,
            lister,
            submitted: RefCell::new(None),
        }
    }

    /// Fonctionnalités (lecture, pour les pages).
    pub fn features(&self) -> &Features {
        &self.features
    }

    /// Fonctionnalités (cas d'usage, pour les pages).
    pub fn features_mut(&mut self) -> &mut Features {
        &mut self.features
    }

    /// Comptes et groupes du système.
    pub fn directory(&self) -> &Directory {
        &self.directory
    }

    /// Le panneau est chargé et utilisable.
    pub fn is_ready(&self) -> bool {
        matches!(self.state, State::Ready(_))
    }

    /// Tâche : crée un fichier d'identifiants (action immédiate du helper,
    /// authentification polkit). À lancer hors du thread GTK.
    pub fn write_credentials_job(
        &self,
        request: CredentialsRequest,
    ) -> Box<dyn FnOnce() -> Result<String, CredentialsError> + Send> {
        let store = self.store.clone();
        Box::new(move || {
            if let Some(problem) = request.problems().first() {
                return Err(CredentialsError::Failed((*problem).to_owned()));
            }
            store.write(&request)?;
            Ok(request.name.clone())
        })
    }

    /// Note qu'un fichier d'identifiants vient d'être créé.
    pub fn credentials_written(&mut self, name: &str) {
        self.features.credentials.add_file(name);
    }

    /// Tâche : serveurs Samba du réseau.
    pub fn discover_job(&self) -> Box<dyn FnOnce() -> Result<Vec<SambaHost>, ListError> + Send> {
        let browser = self.browser.clone();
        Box::new(move || browser.discover().map(discovery::domain::sort_hosts))
    }

    /// Tâche : partages d'un serveur. Les identifiants saisis priment sur le
    /// fichier d'identifiants (lisible seulement s'il appartient à l'utilisateur).
    pub fn list_shares_job(
        &self,
        host: String,
        username: String,
        password: SecretString,
        credentials_file: String,
    ) -> Box<dyn FnOnce() -> Result<Vec<String>, ListError> + Send> {
        let lister = self.lister.clone();
        let fs = self.ports.fs.clone();
        let file = self.ports.paths.resolve(Path::new(&credentials_file));
        Box::new(move || {
            let content = (!credentials_file.is_empty())
                .then(|| fs.read(&file).ok().flatten())
                .flatten()
                .map(|b| String::from_utf8_lossy(&b).into_owned());
            if username.is_empty() && !credentials_file.is_empty() && content.is_none() {
                // Fichier root-only (`/etc/samba/credentials`) : saisie nécessaire.
                return Err(ListError::AccessDenied);
            }
            discovery::domain::list_shares(
                lister.as_ref(),
                &host,
                &username,
                password,
                content.as_deref(),
            )
        })
    }

    /// Tâche : propriétaire (compte Unix) d'un dossier, pour `force user`.
    pub fn folder_owner_job(&self, folder: String) -> Box<dyn FnOnce() -> Option<String> + Send> {
        let fs = self.ports.fs.clone();
        let users = self.ports.users.clone();
        let real = self.ports.paths.resolve(Path::new(&folder));
        Box::new(move || {
            let uid = fs.metadata(&real).ok().flatten()?.uid;
            users
                .users()
                .ok()?
                .into_iter()
                .find(|u| u.uid == uid)
                .map(|u| u.name)
        })
    }

    fn degrade(&mut self, issues: Vec<Issue>) {
        for feature in self.features.all_mut() {
            feature.unload();
        }
        self.features.requirements.unload();
        self.state = State::Degraded(issues);
    }

    fn files_need_writing(&self, ready: &Ready) -> bool {
        ready.regenerate.is_some()
            || ready.migration.is_some()
            || self.features.all().iter().any(|f| f.has_pending_changes())
    }
}

fn issue(message: &str, file: &ReadFile, detail: String) -> Vec<Issue> {
    vec![Issue::error(message)
        .with_path(file.real_path.clone())
        .with_detail(detail)]
}

/// Ce que donne l'interprétation des fichiers lus.
struct Interpreted {
    sections: nix::Sections,
    regenerate: Option<String>,
    issues: Vec<Issue>,
    migration: Option<LegacySambaMigration>,
}

fn sections_of(remote: Vec<RemoteShare>, local: Vec<LocalShare>) -> nix::Sections {
    let json = |v: Result<serde_json::Value, _>| v.unwrap_or(serde_json::Value::Null);
    let mut sections = nix::Sections::new();
    sections.insert(
        remote::SECTION.into(),
        json(serde_json::to_value(remote::domain::RemoteSettings {
            items: remote,
        })),
    );
    sections.insert(
        local::SECTION.into(),
        json(serde_json::to_value(local::domain::LocalSettings {
            items: local,
        })),
    );
    sections
}

fn stored<T: serde::de::DeserializeOwned + Default>(
    sections: &nix::Sections,
    key: &str,
) -> Result<T, String> {
    match sections.get(key) {
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| e.to_string()),
        None => Ok(T::default()),
    }
}

/// Lit `samba.nix` ; tout ce qui n'est pas compris met le panneau en `Degraded`.
fn parse_client(file: &ReadFile, what: &str) -> Result<Vec<RemoteShare>, Vec<Issue>> {
    let Some(text) = file.text() else {
        return Ok(vec![]);
    };
    let refuse = |detail: String| {
        issue(
            &format!("{what} cannot be understood; nothing will be overwritten"),
            file,
            format!("{detail}\n\n{text}"),
        )
    };
    let parsed = remote::infrastructure::read(&text).map_err(refuse)?;
    if !parsed.foreign.is_empty() {
        return Err(refuse(format!(
            "Not understood: {}. Free-form settings belong in customConfig/default.nix.",
            parsed.foreign.join(", ")
        )));
    }
    Ok(parsed.shares)
}

fn parse_server(file: &ReadFile, what: &str) -> Result<Vec<LocalShare>, Vec<Issue>> {
    let Some(text) = file.text() else {
        return Ok(vec![]);
    };
    let refuse = |detail: String| {
        issue(
            &format!("{what} cannot be understood; nothing will be overwritten"),
            file,
            format!("{detail}\n\n{text}"),
        )
    };
    let parsed = local::infrastructure::read(&text).map_err(refuse)?;
    if !parsed.foreign.is_empty() {
        return Err(refuse(format!(
            "Not understood: {}. Free-form settings belong in customConfig/default.nix.",
            parsed.foreign.join(", ")
        )));
    }
    Ok(parsed.shares)
}

/// Reprend les libellés et raccourcis déjà connus.
fn with_known(mut parsed: Vec<RemoteShare>, known: &[RemoteShare]) -> Vec<RemoteShare> {
    for share in &mut parsed {
        if let Some(old) = known.iter().find(|k| k.mount_path == share.mount_path) {
            share.label.clone_from(&old.label);
            share.show_on_desktop = old.show_on_desktop;
        }
    }
    parsed
}

/// Libellés des signets GTK de l'ancienne application (`file://chemin libellé`).
fn with_bookmark_labels(mut parsed: Vec<RemoteShare>, bookmarks: &[String]) -> Vec<RemoteShare> {
    for share in &mut parsed {
        let prefix = format!("file://{} ", share.mount_path);
        if let Some(label) = bookmarks.iter().find_map(|l| l.strip_prefix(&prefix)) {
            if !label.trim().is_empty() {
                share.label = label.trim().to_owned();
            }
        }
    }
    parsed
}

fn take_over(file: &nix::SettingsFile, snapshot: &Snapshot) -> Result<Interpreted, Vec<Issue>> {
    let settings_issue = |e: String| issue("settings.json cannot be read", &snapshot.settings, e);
    let remote_stored: remote::domain::RemoteSettings =
        stored(&file.settings, remote::SECTION).map_err(settings_issue)?;
    let local_stored: local::domain::LocalSettings = stored(&file.settings, local::SECTION)
        .map_err(|e| issue("settings.json cannot be read", &snapshot.settings, e))?;
    let mut remote_items = remote_stored.items.clone();
    let mut local_items = local_stored.items.clone();
    let mut regenerate = None;
    let mut issues = Vec::new();
    let mut note = |message: &str, taken: bool, f: &ReadFile, issues: &mut Vec<Issue>| {
        regenerate = Some(message.to_owned());
        if taken {
            issues.push(
                Issue::new(Severity::Info, message.to_owned()).with_path(f.real_path.clone()),
            );
        }
    };
    match file.check(CLIENT_FILE, snapshot.client.content.as_deref()) {
        FingerprintCheck::Unchanged => {}
        FingerprintCheck::Missing => {
            note(
                "samba.nix is missing and will be regenerated",
                false,
                &snapshot.client,
                &mut issues,
            );
        }
        _ => {
            let parsed = parse_client(&snapshot.client, "samba.nix")?;
            let merged = with_known(parsed, &remote_stored.items);
            let changed = merged != remote_stored.items;
            remote_items = merged;
            note(
                if changed {
                    "Manual changes in samba.nix were taken over"
                } else {
                    "samba.nix was reformatted and will be regenerated"
                },
                changed,
                &snapshot.client,
                &mut issues,
            );
        }
    }
    match (&snapshot.server.content, local_stored.items.is_empty()) {
        (None, true) => {}
        (None, false) => {
            note(
                "samba-server.nix is missing and will be regenerated",
                false,
                &snapshot.server,
                &mut issues,
            );
        }
        (Some(_), _) => {
            if file.check(SERVER_FILE, snapshot.server.content.as_deref())
                != FingerprintCheck::Unchanged
            {
                let parsed = parse_server(&snapshot.server, "samba-server.nix")?;
                let changed = parsed != local_stored.items;
                local_items = parsed;
                note(
                    if changed {
                        "Manual changes in samba-server.nix were taken over"
                    } else {
                        "samba-server.nix was reformatted and will be regenerated"
                    },
                    changed,
                    &snapshot.server,
                    &mut issues,
                );
            }
        }
    }
    let mut sections = file.settings.clone();
    if regenerate.is_some() {
        let fresh = sections_of(remote_items, local_items);
        sections.extend(fresh);
    }
    Ok(Interpreted {
        sections,
        regenerate,
        issues,
        migration: None,
    })
}

/// Interprète les fichiers lus (tableau des empreintes de §4.5). Prudent :
/// tout ce que le panneau ne sait pas relire le met en `Degraded`, et rien
/// n'est écrasé.
fn interpret(snapshot: &Snapshot) -> Result<Interpreted, Vec<Issue>> {
    let any_legacy = [
        &snapshot.legacy_client,
        &snapshot.legacy_setup,
        &snapshot.legacy_server,
    ]
    .iter()
    .any(|f| f.content.is_some());
    let mut out = match &snapshot.settings.content {
        Some(bytes) => {
            let file = nix::decode_settings(bytes).map_err(|e| match e {
                SettingsError::FutureVersion(version) => issue(
                    "settings.json was written by a newer version of the Control Center; nothing will be changed",
                    &snapshot.settings,
                    format!("data_version {version} > {}", DESCRIPTOR.data_version),
                ),
                SettingsError::Unreadable(message) => {
                    issue("settings.json cannot be read", &snapshot.settings, message)
                }
            })?;
            let mut out = take_over(&file, snapshot)?;
            if any_legacy {
                out.issues.push(Issue::new(
                    Severity::Warning,
                    "The old Samba files of customConfig are still present and are not read; remove them to avoid conflicting definitions",
                ));
            }
            out
        }
        None if snapshot.client.content.is_some() || snapshot.server.content.is_some() => {
            let remote = parse_client(&snapshot.client, "samba.nix")?;
            let local = parse_server(&snapshot.server, "samba-server.nix")?;
            Interpreted {
                sections: sections_of(remote, local),
                regenerate: Some(
                    "settings.json is missing and will be created from the .nix files".into(),
                ),
                issues: vec![],
                migration: None,
            }
        }
        None if any_legacy => {
            let remote = parse_client(&snapshot.legacy_client, "The old samba.nix")?;
            // `samba_setup.nix` ne porte que des prérequis : il doit rester lisible.
            parse_client(&snapshot.legacy_setup, "The old samba_setup.nix")?;
            let local = parse_server(&snapshot.legacy_server, "The old samba-server.nix")?;
            let migration = LegacySambaMigration::detect(snapshot).map_err(|detail| {
                issue(
                    "The old Samba files cannot be migrated; they are left in place",
                    &snapshot.legacy_client,
                    detail,
                )
            })?;
            Interpreted {
                sections: sections_of(
                    with_bookmark_labels(remote, &snapshot.legacy_bookmarks),
                    local,
                ),
                regenerate: Some("The old Samba files will be migrated".into()),
                issues: vec![],
                migration,
            }
        }
        None => Interpreted {
            sections: nix::Sections::new(),
            regenerate: None,
            issues: vec![],
            migration: None,
        },
    };
    out.issues.extend(snapshot.user_failures.iter().map(|m| {
        Issue::warning("A bookmark or desktop shortcut could not be updated").with_detail(m.clone())
    }));
    Ok(out)
}

impl PanelBackend for NetworkSharesBackend {
    fn descriptor(&self) -> &'static PanelDescriptor {
        &DESCRIPTOR
    }

    fn load_job(&self) -> LoadJob {
        let ports = self.ports.clone();
        let submitted = self.submitted.borrow().clone();
        Box::new(move || {
            let mut snapshot = match ports.mode {
                RunMode::Demo => files::demo_snapshot(&ports.paths)?,
                RunMode::System => files::read_snapshot(&ports)?,
            };
            // L'application a réussi si `settings.json` est celui qu'on a
            // soumis : alors seulement, signets et raccourcis (§5.7).
            if let Some(sent) = submitted {
                if snapshot.settings.content.as_deref() == Some(sent.settings_json.as_bytes()) {
                    let ops = bookmarks::domain::plan(&sent.before, &sent.after);
                    snapshot.user_failures =
                        bookmarks::infrastructure::apply(ports.desktop.as_ref(), &ops);
                }
            }
            Ok(Loaded::new(snapshot))
        })
    }

    fn on_loaded(&mut self, loaded: Loaded) -> Result<(), PanelError> {
        let snapshot = loaded.downcast::<Snapshot>()?;
        self.submitted.borrow_mut().take();
        let found = match interpret(&snapshot) {
            Ok(found) => found,
            Err(issues) => {
                self.degrade(issues);
                return Ok(());
            }
        };
        let mut errors = Vec::new();
        for feature in self.features.all_mut() {
            if let Err(message) = feature.load(found.sections.get(feature.name())) {
                errors.push(format!("section {:?}: {message}", feature.name()));
            }
        }
        if !errors.is_empty() {
            let issues = issue(
                "settings.json cannot be read",
                &snapshot.settings,
                errors.join("\n"),
            );
            self.degrade(issues);
            return Ok(());
        }
        self.directory = Directory {
            users: snapshot.users.clone(),
            groups: snapshot.groups.clone(),
        };
        self.features
            .local
            .set_system_accounts(snapshot.accounts.clone());
        self.features
            .credentials
            .set_files(snapshot.credentials_files.clone());
        self.features
            .requirements
            .observe(snapshot.client.text().as_deref());
        let mut regenerate = found.regenerate;
        if regenerate.is_none() && !self.features.requirements.missing().is_empty() {
            regenerate = Some("The prerequisites of CIFS mounts will be added".into());
        }
        self.state = State::Ready(Box::new(Ready {
            snapshot,
            regenerate,
            issues: found.issues,
            migration: found.migration,
        }));
        Ok(())
    }

    fn on_load_failed(&mut self, error: PanelError) {
        let issue = match &error {
            PanelError::Read { path, message } | PanelError::Parse { path, message } => {
                Issue::error("The Network Shares settings cannot be read")
                    .with_path(path.clone())
                    .with_detail(message.clone())
            }
            other => Issue::error("The Network Shares panel cannot be loaded")
                .with_detail(other.to_string()),
        };
        self.degrade(vec![issue]);
    }

    fn availability(&self) -> Availability {
        match &self.state {
            State::NotLoaded | State::Ready(_) => Availability::Available,
            State::Degraded(issues) => Availability::Degraded(issues.clone()),
        }
    }

    fn health(&self) -> Vec<Issue> {
        match &self.state {
            State::Degraded(issues) => issues.clone(),
            State::Ready(ready) => {
                let mut out = ready.issues.clone();
                for share in self.features.remote.leaking_credentials() {
                    out.push(
                        Issue::warning(
                            "A credentials file under /etc/nixos is copied to the Nix store, readable by everyone",
                        )
                        .with_detail(format!(
                            "{}: {}. Create a credentials file in /etc/samba/credentials, select it in the share, then delete the old file.",
                            share.mount_path, share.credentials
                        )),
                    );
                }
                for missing in self.features.requirements.missing() {
                    out.push(Issue::new(Severity::Info, missing.message()));
                }
                out
            }
            State::NotLoaded => vec![],
        }
    }

    fn has_pending_changes(&self) -> bool {
        match &self.state {
            State::Ready(ready) => self.files_need_writing(ready),
            _ => false,
        }
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let State::Ready(ready) = &self.state else {
            return vec![];
        };
        let mut out = Vec::new();
        if let Some(migration) = &ready.migration {
            out.push(ChangeDescription::new(
                ChangeKind::Migration,
                migration.describe(),
            ));
        }
        if let Some(reason) = &ready.regenerate {
            if ready.migration.is_none() {
                out.push(ChangeDescription::new(ChangeKind::Modified, reason.clone()));
            }
        }
        for feature in self.features.all() {
            out.extend(feature.pending_summary());
        }
        out
    }

    fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let errors: Vec<_> = self
            .features
            .all()
            .iter()
            .flat_map(|f| f.validate())
            .collect();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn contribution(&self) -> Result<Contribution, PanelError> {
        let ready = match &self.state {
            State::NotLoaded => return Err(PanelError::NotLoaded),
            State::Degraded(issues) => return Err(PanelError::Degraded(issues.clone())),
            State::Ready(ready) => ready,
        };
        self.validate().map_err(PanelError::Invalid)?;
        let mut contribution = Contribution::empty();
        if !self.files_need_writing(ready) {
            return Ok(contribution);
        }
        let (client, server) = nix::generate_nix(&self.features).map_err(PanelError::Other)?;
        let json = nix::encode_settings(&self.features, &client, server.as_deref())
            .map_err(PanelError::Other)?;
        contribution.files = vec![
            FileOp::Write {
                path: ready.snapshot.client.path.clone(),
                content: client,
                expected: ready.snapshot.client.expected.clone(),
            },
            FileOp::Write {
                path: ready.snapshot.settings.path.clone(),
                content: json.clone(),
                expected: ready.snapshot.settings.expected.clone(),
            },
        ];
        match &server {
            Some(text) => contribution.files.push(FileOp::Write {
                path: ready.snapshot.server.path.clone(),
                content: text.clone(),
                expected: ready.snapshot.server.expected.clone(),
            }),
            None if ready.snapshot.server.content.is_some() => {
                contribution.files.push(FileOp::Delete {
                    path: ready.snapshot.server.path.clone(),
                    expected: ready.snapshot.server.expected.clone(),
                });
            }
            None => {}
        }
        let local = &self.features.local;
        for user in local.accounts_to_remove() {
            contribution
                .actions
                .push(SambaAction::RemoveSambaAccount { user }.to_value());
        }
        for (name, password) in local.passwords_to_set() {
            let user = SambaUser::new(name).map_err(PanelError::Other)?;
            let id = SambaAction::password_secret_id(&user).map_err(PanelError::Other)?;
            contribution.actions.push(
                SambaAction::SetSambaPassword {
                    user,
                    secret: id.clone(),
                }
                .to_value(),
            );
            contribution.secrets.push(Secret::new(
                id,
                SecretString::from(password.expose_secret().to_owned()),
            ));
        }
        // Reconstruction « pour le prochain démarrage » (question ouverte 1,
        // décision provisoire : comme nix-samba).
        contribution.rebuild = RebuildMode::Boot;
        *self.submitted.borrow_mut() = Some(Submitted {
            settings_json: json,
            before: entries(self.features.remote.loaded_items()),
            after: entries(self.features.remote.items()),
        });
        Ok(contribution)
    }

    fn discard(&mut self) {
        for feature in self.features.all_mut() {
            feature.discard();
        }
    }

    fn migrations(&self) -> Vec<Box<dyn Migration>> {
        match &self.state {
            State::Ready(ready) => ready
                .migration
                .clone()
                .map(|m| Box::new(m) as Box<dyn Migration>)
                .into_iter()
                .collect(),
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests;
