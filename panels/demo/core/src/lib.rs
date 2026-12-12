//! Panneau de démonstration (`demo`) : exemple vivant et test du contrat de
//! `glfos-panel-api` (IMPL-00, puis INTEG-00).
//!
//! Il implémente **tout** le contrat de façon triviale :
//! - un descripteur avec fichiers gérés et ancien fichier repris ;
//! - un backend à chargement asynchrone, avec les six cas d'empreinte de §4.5
//!   (identique, modifié et repris, modifié non reconnu, JSON absent, `.nix`
//!   absent, version future) et l'état `Degraded` en cas d'erreur de lecture ;
//! - une contribution (`settings.json` + `demo.nix`, mode `switch`) ;
//! - un `PrivilegedHandler` (action après reconstruction, action immédiate,
//!   action avec secret) ;
//! - une migration « version 0 » (`customConfig/demo.nix`) ;
//! - des données factices pour le mode `--demo`.
//!
//! Organisation par fonctionnalité (§4.8) : une seule, `message`.

pub mod message;
pub mod migration;
pub mod nix;
pub mod privileged;

use glfos_core::contract::{Ports, RunMode};
use glfos_core::entity::{ApplyPlan, ApplyRequest, HelperCommand, PanelPlan};
use glfos_panel_api::secrecy::SecretString;
use glfos_panel_api::{
    Availability, ChangeDescription, ChangeKind, Contribution, FileOp, Fingerprint, Issue, LoadJob,
    Loaded, Migration, PanelBackend, PanelDescriptor, PanelError, PanelGroup, PrivilegedHandler,
    RebuildMode, Secret, SecretId, Severity, ValidationError,
};

use message::domain::{self, DemoSettings};
use message::infrastructure::{demo_snapshot, read_snapshot, Snapshot};
use migration::LegacyDemoMigration;
use nix::{decode_settings, encode_settings, generate_nix, read_nix, SettingsError, NIX_FILE};
use privileged::{DemoAction, DemoHandler, PIN_SECRET};

/// Descripteur du panneau de démonstration.
pub static DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "demo",
    title: "Demo",
    icon_name: "applications-science-symbolic",
    group: PanelGroup::System,
    order: 1000,
    keywords: &["demo", "example", "test"],
    managed_files: &["settings.json", "demo.nix"],
    legacy_files: &["customConfig/demo.nix"],
    data_version: 1,
};

/// Convention du registre : descripteur statique.
pub fn descriptor() -> &'static PanelDescriptor {
    &DESCRIPTOR
}

/// Convention du registre : type concret du backend.
pub type Backend = DemoBackend;

/// Convention du registre : construction du backend avec les ports partagés.
pub fn backend(ports: &Ports) -> Backend {
    DemoBackend::new(ports.clone())
}

/// Convention du registre : handler des actions root.
pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>> {
    Some(Box::new(DemoHandler))
}

/// État chargé et modifiable.
#[derive(Debug, Clone)]
struct Ready {
    snapshot: Snapshot,
    loaded: DemoSettings,
    current: DemoSettings,
    /// Raison pour laquelle les fichiers doivent être réécrits même sans
    /// modification de l'utilisateur (JSON absent, `.nix` repris…).
    regenerate: Option<String>,
    issues: Vec<Issue>,
    migration: Option<LegacyDemoMigration>,
}

#[derive(Debug, Clone)]
enum State {
    NotLoaded,
    Ready(Box<Ready>),
    Degraded(Vec<Issue>),
}

/// Backend du panneau de démonstration.
pub struct DemoBackend {
    ports: Ports,
    state: State,
    marker: Option<String>,
    pin: Option<SecretString>,
}

impl std::fmt::Debug for DemoBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DemoBackend")
            .field("state", &self.state)
            .field("marker", &self.marker)
            .field("pin", &self.pin.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

impl DemoBackend {
    /// Backend non chargé.
    pub fn new(ports: Ports) -> Self {
        DemoBackend {
            ports,
            state: State::NotLoaded,
            marker: None,
            pin: None,
        }
    }

    /// Réglages courants (`None` tant que le panneau n'est pas chargé ou s'il
    /// est en `Degraded`).
    pub fn settings(&self) -> Option<&DemoSettings> {
        match &self.state {
            State::Ready(ready) => Some(&ready.current),
            _ => None,
        }
    }

    /// Cas d'usage : activer ou désactiver le fichier `/etc/glfos-demo.txt`.
    pub fn set_enabled(&mut self, enabled: bool) {
        if let State::Ready(ready) = &mut self.state {
            ready.current.enabled = enabled;
        }
    }

    /// Cas d'usage : changer le message. La validation est faite par
    /// [`PanelBackend::validate`] (et en direct par [`domain::validate_message`]).
    pub fn set_message(&mut self, message: impl Into<String>) {
        if let State::Ready(ready) = &mut self.state {
            ready.current.message = message.into();
        }
    }

    /// Cas d'usage : demander l'action root `write_marker` après reconstruction.
    pub fn set_marker(&mut self, text: Option<String>) {
        self.marker = text;
    }

    /// Cas d'usage : demander l'action `write_secret_digest` avec ce code PIN.
    pub fn set_pin(&mut self, pin: Option<SecretString>) {
        self.pin = pin;
    }

    /// Cas d'usage, réglage immédiat (§3.3, §5.6) : requête à confier à
    /// `ports.executor` hors du thread GTK.
    pub fn immediate_marker_request(&self, text: &str) -> Result<ApplyRequest, ValidationError> {
        domain::validate_message(text)?;
        let action = DemoAction::WriteMarker {
            text: text.to_owned(),
            immediate: true,
        };
        Ok(ApplyRequest::new(
            HelperCommand::Immediate,
            ApplyPlan {
                rebuild: RebuildMode::None,
                wiring: vec![],
                panels: vec![PanelPlan {
                    panel: DESCRIPTOR.id.to_owned(),
                    data_version: DESCRIPTOR.data_version,
                    files: vec![],
                    actions: vec![action.to_value()],
                }],
                secrets: vec![],
            },
        ))
    }

    fn files_need_writing(ready: &Ready) -> bool {
        ready.current != ready.loaded || ready.regenerate.is_some() || ready.migration.is_some()
    }
}

/// Interprète les fichiers lus (tableau des empreintes de §4.5).
fn interpret(snapshot: Snapshot) -> State {
    let degraded = |message: &str, file: &message::infrastructure::ReadFile, detail: String| {
        State::Degraded(vec![Issue::error(message)
            .with_path(file.real_path.clone())
            .with_detail(detail)])
    };
    let nix_text = snapshot
        .nix
        .content
        .as_deref()
        .map(|b| String::from_utf8_lossy(b).into_owned());

    let (loaded, regenerate, issues) = match &snapshot.settings.content {
        Some(bytes) => match decode_settings(bytes) {
            Err(SettingsError::FutureVersion(version)) => {
                return degraded(
                    "settings.json was written by a newer version of the Control Center; nothing will be changed",
                    &snapshot.settings,
                    format!("data_version {version} > {}", DESCRIPTOR.data_version),
                )
            }
            Err(SettingsError::Unreadable(message)) => {
                return degraded("settings.json cannot be read", &snapshot.settings, message)
            }
            Ok(file) => {
                let recorded = file.generated.get(NIX_FILE).map(|g| g.sha256.clone());
                match (&snapshot.nix.content, nix_text) {
                    (Some(bytes), _) if recorded == Some(Fingerprint::of(bytes)) => {
                        (file.settings.message, None, vec![])
                    }
                    (Some(_), Some(text)) => match read_nix(&text) {
                        Some(from_nix) => (
                            from_nix,
                            Some(String::from("Manual changes in demo.nix were taken over")),
                            vec![Issue::new(
                                Severity::Info,
                                "Manual changes in demo.nix were taken over",
                            )
                            .with_path(snapshot.nix.real_path.clone())
                            .with_detail(text)],
                        ),
                        None => {
                            return degraded(
                                "demo.nix was modified by hand and cannot be understood; nothing will be overwritten",
                                &snapshot.nix,
                                text,
                            )
                        }
                    },
                    // `nix_text` est `Some` dès que le contenu l'est : seul le cas
                    // « .nix absent » arrive ici.
                    _ => (
                        file.settings.message,
                        Some(String::from("demo.nix is missing and will be regenerated")),
                        vec![],
                    ),
                }
            }
        },
        None => match nix_text {
            Some(text) => match read_nix(&text) {
                Some(from_nix) => (
                    from_nix,
                    Some(String::from("settings.json is missing and will be created from demo.nix")),
                    vec![],
                ),
                None => {
                    return degraded(
                        "demo.nix cannot be understood; nothing will be overwritten",
                        &snapshot.nix,
                        text,
                    )
                }
            },
            None => match &snapshot.legacy.content {
                Some(bytes) => match read_nix(&String::from_utf8_lossy(bytes)) {
                    Some(from_legacy) => (
                        from_legacy,
                        Some(String::from("The legacy demo file will be migrated")),
                        vec![],
                    ),
                    None => {
                        return degraded(
                            "The legacy demo file cannot be understood; it is left in place",
                            &snapshot.legacy,
                            String::from_utf8_lossy(bytes).into_owned(),
                        )
                    }
                },
                None => (DemoSettings::default(), None, vec![]),
            },
        },
    };

    let migration = LegacyDemoMigration::detect(&snapshot.legacy, snapshot.default_nix.as_ref());
    State::Ready(Box::new(Ready {
        current: loaded.clone(),
        loaded,
        regenerate,
        issues,
        migration,
        snapshot,
    }))
}

impl PanelBackend for DemoBackend {
    fn descriptor(&self) -> &'static PanelDescriptor {
        &DESCRIPTOR
    }

    fn load_job(&self) -> LoadJob {
        let fs = self.ports.fs.clone();
        let paths = self.ports.paths.clone();
        let mode = self.ports.mode;
        Box::new(move || {
            let snapshot = match mode {
                RunMode::Demo => demo_snapshot(&paths)?,
                RunMode::System => read_snapshot(fs.as_ref(), &paths)?,
            };
            Ok(Loaded::new(snapshot))
        })
    }

    fn on_loaded(&mut self, loaded: Loaded) -> Result<(), PanelError> {
        let snapshot = loaded.downcast::<Snapshot>()?;
        self.state = interpret(snapshot);
        self.marker = None;
        self.pin = None;
        Ok(())
    }

    fn on_load_failed(&mut self, error: PanelError) {
        let issue = match &error {
            PanelError::Read { path, message } | PanelError::Parse { path, message } => {
                Issue::error("The demo panel files cannot be read")
                    .with_path(path.clone())
                    .with_detail(message.clone())
            }
            other => Issue::error("The demo panel cannot be loaded").with_detail(other.to_string()),
        };
        self.state = State::Degraded(vec![issue]);
        self.marker = None;
        self.pin = None;
    }

    fn availability(&self) -> Availability {
        match &self.state {
            State::NotLoaded | State::Ready(_) => Availability::Available,
            State::Degraded(issues) => Availability::Degraded(issues.clone()),
        }
    }

    fn health(&self) -> Vec<Issue> {
        match &self.state {
            State::NotLoaded => vec![],
            State::Ready(ready) => ready.issues.clone(),
            State::Degraded(issues) => issues.clone(),
        }
    }

    fn has_pending_changes(&self) -> bool {
        match &self.state {
            State::Ready(ready) => {
                Self::files_need_writing(ready) || self.marker.is_some() || self.pin.is_some()
            }
            _ => false,
        }
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let State::Ready(ready) = &self.state else {
            return vec![];
        };
        let mut out = Vec::new();
        if let Some(migration) = &ready.migration {
            out.push(
                ChangeDescription::new(ChangeKind::Migration, migration.describe())
                    .in_feature("message"),
            );
        }
        if let Some(reason) = &ready.regenerate {
            out.push(
                ChangeDescription::new(ChangeKind::Modified, reason.clone()).in_feature("message"),
            );
        }
        if ready.current.enabled != ready.loaded.enabled {
            let summary = if ready.current.enabled {
                "Demo file enabled"
            } else {
                "Demo file disabled"
            };
            out.push(ChangeDescription::new(ChangeKind::Modified, summary).in_feature("message"));
        }
        if ready.current.message != ready.loaded.message {
            let mut change = ChangeDescription::new(ChangeKind::Modified, "Demo message changed")
                .in_feature("message");
            change.detail = Some(format!(
                "{:?} → {:?}",
                ready.loaded.message, ready.current.message
            ));
            out.push(change);
        }
        if self.marker.is_some() {
            out.push(
                ChangeDescription::new(ChangeKind::Added, "Write the demo marker")
                    .in_feature("message"),
            );
        }
        if self.pin.is_some() {
            out.push(
                ChangeDescription::new(ChangeKind::Added, "Store the demo PIN digest")
                    .in_feature("message"),
            );
        }
        out
    }

    fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let State::Ready(ready) = &self.state else {
            return Ok(());
        };
        let mut errors = domain::validate(&ready.current).err().unwrap_or_default();
        if let Some(marker) = &self.marker {
            if let Err(e) = domain::validate_message(marker) {
                errors.push(e);
            }
        }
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
        if Self::files_need_writing(ready) {
            let nix = generate_nix(&ready.current);
            let json = encode_settings(&ready.current, &nix);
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
        if let Some(text) = &self.marker {
            contribution.actions.push(
                DemoAction::WriteMarker {
                    text: text.clone(),
                    immediate: false,
                }
                .to_value(),
            );
        }
        if let Some(pin) = &self.pin {
            let id = SecretId::new(PIN_SECRET).map_err(PanelError::Other)?;
            contribution
                .actions
                .push(DemoAction::WriteSecretDigest { secret: id.clone() }.to_value());
            contribution.secrets.push(Secret::new(id, pin.clone()));
        }
        Ok(contribution)
    }

    fn discard(&mut self) {
        if let State::Ready(ready) = &mut self.state {
            ready.current = ready.loaded.clone();
        }
        self.marker = None;
        self.pin = None;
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
