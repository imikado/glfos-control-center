//! Panneau « {{title}} » (`{{id}}`, groupe `{{group}}`) : métier, sans GTK.
//!
//! Généré par `cargo xtask new-panel` (spec §4.7). Ce fichier **assemble** les
//! fonctionnalités du panneau (§4.8) et implémente `PanelBackend` en leur
//! déléguant ; il ne contient pas de logique métier. Une fonctionnalité de
//! plus : `cargo xtask new-feature {{id}} <fonctionnalité>`.
//!
//! - `<fonctionnalité>/` : un module par fonctionnalité (`domain/`, `infrastructure/`) ;
//! - `files` : lecture des fichiers du panneau, dans la `LoadJob` ;
//! - `nix` : `settings.json` ↔ `{{id}}.nix` (générateur, lecteur).

pub mod files;
pub mod nix;

use glfos_core::contract::{Ports, RunMode};
use glfos_panel_api::{
    Availability, ChangeDescription, ChangeKind, Contribution, FileOp, Issue, LoadJob, Loaded,
    PanelBackend, PanelDescriptor, PanelError, PanelGroup, PrivilegedHandler, RebuildMode,
    ValidationError,
};

use files::{ReadFile, Snapshot};
use nix::SettingsError;

/// Descripteur du panneau (§4.3). Titre et mots-clés sont des msgids
/// gettext, en anglais (§8.4).
pub static DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "{{id}}",
    title: "{{title}}",
    // Icône provisoire du thème ; une icône propre au panneau va dans
    // `panels/{{id}}/data/icons/` (installée par package.nix).
    icon_name: "preferences-system-symbolic",
    group: PanelGroup::{{Group}},
    order: 500,
    keywords: &["{{id}}"],
    managed_files: &[nix::SETTINGS_FILE, nix::NIX_FILE],
    legacy_files: &[],
    data_version: 1,
};

/// Convention du registre : descripteur statique.
pub fn descriptor() -> &'static PanelDescriptor {
    &DESCRIPTOR
}

/// Convention du registre : type concret du backend.
pub type Backend = {{Camel}}Backend;

/// Convention du registre : construction du backend avec les ports partagés.
pub fn backend(ports: &Ports) -> Backend {
    {{Camel}}Backend::new(ports.clone())
}

/// Convention du registre : handler des actions root (aucune pour l'instant ;
/// modèle : `panels/demo/core/src/privileged.rs`).
pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>> {
    None
}

/// Une fonctionnalité, vue par l'assemblage (§4.8). Chaque fonctionnalité a
/// sa section dans `settings.json`, du nom de son module.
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

/// Les fonctionnalités du panneau, une par champ.
#[derive(Debug, Default)]
pub struct Features {
    // xtask:fields (cargo xtask new-feature ajoute les champs au-dessus)
}

impl Features {
    /// Toutes les fonctionnalités, dans l'ordre de déclaration.
    pub fn all(&self) -> Vec<&dyn Feature> {
        vec![
            // xtask:all (cargo xtask new-feature)
        ]
    }

    /// Toutes les fonctionnalités, modifiables.
    pub fn all_mut(&mut self) -> Vec<&mut dyn Feature> {
        vec![
            // xtask:all-mut (cargo xtask new-feature)
        ]
    }
}

#[derive(Debug)]
struct Ready {
    snapshot: Snapshot,
    /// Raison pour laquelle les fichiers doivent être réécrits même sans
    /// modification de l'utilisateur (`.nix` absent…).
    regenerate: Option<String>,
}

#[derive(Debug)]
enum State {
    NotLoaded,
    Ready(Box<Ready>),
    Degraded(Vec<Issue>),
}

/// Backend du panneau `{{id}}`.
#[derive(Debug)]
pub struct {{Camel}}Backend {
    ports: Ports,
    state: State,
    features: Features,
}

impl {{Camel}}Backend {
    /// Backend non chargé.
    pub fn new(ports: Ports) -> Self {
        {{Camel}}Backend {
            ports,
            state: State::NotLoaded,
            features: Features::default(),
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

    fn degrade(&mut self, issues: Vec<Issue>) {
        for feature in self.features.all_mut() {
            feature.unload();
        }
        self.state = State::Degraded(issues);
    }

    fn files_need_writing(&self, ready: &Ready) -> bool {
        ready.regenerate.is_some() || self.features.all().iter().any(|f| f.has_pending_changes())
    }
}

fn issue(message: &str, file: &ReadFile, detail: String) -> Vec<Issue> {
    vec![Issue::error(message)
        .with_path(file.real_path.clone())
        .with_detail(detail)]
}

/// Interprète les fichiers lus (§4.5). Prudent : tout ce que le panneau ne
/// sait pas relire le met en `Degraded`, et rien n'est écrasé.
fn interpret(snapshot: &Snapshot) -> Result<(nix::Sections, Option<String>), Vec<Issue>> {
    match (&snapshot.settings.content, &snapshot.nix.content) {
        (Some(bytes), nix_content) => {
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
            match nix_content {
                Some(nix_bytes) if !file.records(nix::NIX_FILE, nix_bytes) => Err(issue(
                    "{{id}}.nix was modified by hand; nothing will be overwritten",
                    &snapshot.nix,
                    String::from_utf8_lossy(nix_bytes).into_owned(),
                )),
                Some(_) => Ok((file.settings, None)),
                None => Ok((
                    file.settings,
                    Some(String::from("{{id}}.nix is missing and will be regenerated")),
                )),
            }
        }
        (None, Some(nix_bytes)) => Err(issue(
            "{{id}}.nix exists without settings.json and cannot be read; nothing will be overwritten",
            &snapshot.nix,
            String::from_utf8_lossy(nix_bytes).into_owned(),
        )),
        (None, None) => Ok((nix::Sections::new(), None)),
    }
}

impl PanelBackend for {{Camel}}Backend {
    fn descriptor(&self) -> &'static PanelDescriptor {
        &DESCRIPTOR
    }

    fn load_job(&self) -> LoadJob {
        let fs = self.ports.fs.clone();
        let paths = self.ports.paths.clone();
        let mode = self.ports.mode;
        Box::new(move || {
            let snapshot = match mode {
                RunMode::Demo => files::demo_snapshot(&paths)?,
                RunMode::System => files::read_snapshot(fs.as_ref(), &paths)?,
            };
            Ok(Loaded::new(snapshot))
        })
    }

    fn on_loaded(&mut self, loaded: Loaded) -> Result<(), PanelError> {
        let snapshot = loaded.downcast::<Snapshot>()?;
        let (sections, regenerate) = match interpret(&snapshot) {
            Ok(found) => found,
            Err(issues) => {
                self.degrade(issues);
                return Ok(());
            }
        };
        let mut errors = Vec::new();
        for feature in self.features.all_mut() {
            if let Err(message) = feature.load(sections.get(feature.name())) {
                errors.push(format!("section {:?}: {message}", feature.name()));
            }
        }
        if errors.is_empty() {
            self.state = State::Ready(Box::new(Ready {
                snapshot,
                regenerate,
            }));
        } else {
            let issues = issue(
                "settings.json cannot be read",
                &snapshot.settings,
                errors.join("\n"),
            );
            self.degrade(issues);
        }
        Ok(())
    }

    fn on_load_failed(&mut self, error: PanelError) {
        let issue = match &error {
            PanelError::Read { path, message } | PanelError::Parse { path, message } => {
                Issue::error("The {{title}} settings cannot be read")
                    .with_path(path.clone())
                    .with_detail(message.clone())
            }
            other => Issue::error("The {{title}} panel cannot be loaded")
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
            State::NotLoaded | State::Ready(_) => vec![],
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
        if let Some(reason) = &ready.regenerate {
            out.push(ChangeDescription::new(ChangeKind::Modified, reason.clone()));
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
        if self.files_need_writing(ready) {
            let nix = nix::generate_nix(&self.features);
            let json = nix::encode_settings(&self.features, &nix).map_err(PanelError::Other)?;
            contribution.files = vec![
                FileOp::Write {
                    path: ready.snapshot.nix.path.clone(),
                    content: nix,
                    expected: ready.snapshot.nix.expected.clone(),
                },
                FileOp::Write {
                    path: ready.snapshot.settings.path.clone(),
                    content: json,
                    expected: ready.snapshot.settings.expected.clone(),
                },
            ];
            contribution.rebuild = RebuildMode::Switch;
        }
        Ok(contribution)
    }

    fn discard(&mut self) {
        for feature in self.features.all_mut() {
            feature.discard();
        }
    }
}

#[cfg(test)]
mod tests;
