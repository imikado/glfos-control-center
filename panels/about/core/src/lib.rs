//! Panneau « À propos » (`about`, groupe `system`) : métier, sans GTK. Reprend
//! le nom de la machine de glf-customizer et ajoute les informations du
//! système en lecture seule.
//!
//! Ce fichier **assemble** les fonctionnalités du panneau (§4.8) et
//! implémente `PanelBackend` en leur déléguant ; il ne contient pas de
//! logique métier.
//!
//! - `hostname/` : nom de la machine (domaine : validation en direct) ;
//! - `system_info/` : version de GLF OS, canal, génération, bureau ;
//! - `shared` : interprétation des fichiers lus ;
//! - `files` : lecture des fichiers, dans la `LoadJob` ;
//! - `plan` : du modèle aux fichiers (région persistante de `customized.nix`,
//!   état durable).
//!
//! Le panneau ne gère **aucun** fichier de `GLF-Apps/` : `managed_files` est
//! vide. Il n'a aucune action root. `configuration.nix` n'est jamais modifié.
//!
//! Limite connue (REQ-IMPL-14-001) : l'état durable et la région persistante
//! de `customized.nix` sont partagés avec le panneau Utilisateurs ; un seul
//! des deux peut avoir des modifications en attente à la fois.

pub mod files;
pub mod hostname;
mod plan;
pub mod shared;
pub mod system_info;

use glfos_core::contract::{Ports, RunMode};
use glfos_panel_api::{
    Availability, ChangeDescription, Contribution, Issue, LoadJob, Loaded, PanelBackend,
    PanelDescriptor, PanelError, PanelGroup, PrivilegedHandler, RebuildMode, ValidationError,
};

use files::Snapshot;
use shared::{interpret, Inputs};

/// Descripteur du panneau (§4.3). Titre et mots-clés sont des msgids
/// gettext, en anglais (§8.4).
pub static DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "about",
    title: "About",
    icon_name: "help-about-symbolic",
    group: PanelGroup::System,
    // Dernier de la barre latérale (groupe `system`).
    order: 900,
    keywords: &[
        "about",
        "computer name",
        "hostname",
        "version",
        "generation",
        "channel",
        "desktop",
        "information",
    ],
    // Aucun fichier de `GLF-Apps/` : `customized.nix` et l'état durable sont
    // des fichiers partagés, écrits par régions (§4.6).
    managed_files: &[],
    legacy_files: &[],
    data_version: 1,
};

/// Convention du registre : descripteur statique.
pub fn descriptor() -> &'static PanelDescriptor {
    &DESCRIPTOR
}

/// Convention du registre : type concret du backend.
pub type Backend = AboutBackend;

/// Convention du registre : construction du backend avec les ports partagés.
pub fn backend(ports: &Ports) -> Backend {
    AboutBackend::new(ports.clone())
}

/// Convention du registre : aucune action root.
pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>> {
    None
}

/// Une fonctionnalité, vue par l'assemblage (§4.8).
pub trait Feature {
    /// Nom de la fonctionnalité.
    fn name(&self) -> &'static str;
    /// Charge l'état depuis ce qui a été lu.
    fn load(&mut self, inputs: &Inputs) -> Result<(), String>;
    /// Oublie l'état chargé (panneau non chargé ou `Degraded`).
    fn unload(&mut self);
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
    /// Fonctionnalité `hostname`.
    pub hostname: hostname::Hostname,
    /// Fonctionnalité `system-info`.
    pub system_info: system_info::SystemInfo,
    // xtask:fields (cargo xtask new-feature ajoute les champs au-dessus)
}

impl Features {
    /// Toutes les fonctionnalités, dans l'ordre de déclaration.
    pub fn all(&self) -> Vec<&dyn Feature> {
        vec![
            &self.hostname,
            &self.system_info,
            // xtask:all (cargo xtask new-feature)
        ]
    }

    /// Toutes les fonctionnalités, modifiables.
    pub fn all_mut(&mut self) -> Vec<&mut dyn Feature> {
        vec![
            &mut self.hostname,
            &mut self.system_info,
            // xtask:all-mut (cargo xtask new-feature)
        ]
    }
}

#[derive(Debug)]
struct Ready {
    snapshot: Snapshot,
    inputs: Inputs,
    /// Remarques sans gravité (`health()`).
    issues: Vec<Issue>,
}

#[derive(Debug)]
enum State {
    NotLoaded,
    Ready(Box<Ready>),
    Degraded(Vec<Issue>),
}

/// Backend du panneau `about`.
#[derive(Debug)]
pub struct AboutBackend {
    ports: Ports,
    state: State,
    features: Features,
}

impl AboutBackend {
    /// Backend non chargé.
    pub fn new(ports: Ports) -> Self {
        AboutBackend {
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

    /// Le panneau est chargé et lisible : les pages peuvent s'afficher.
    pub fn is_ready(&self) -> bool {
        matches!(self.state, State::Ready(_))
    }

    fn degrade(&mut self, issues: Vec<Issue>) {
        for feature in self.features.all_mut() {
            feature.unload();
        }
        self.state = State::Degraded(issues);
    }
}

impl PanelBackend for AboutBackend {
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
        let found = interpret(&snapshot);
        let mut errors = Vec::new();
        for feature in self.features.all_mut() {
            if let Err(message) = feature.load(&found.inputs) {
                errors.push(format!("{}: {message}", feature.name()));
            }
        }
        if errors.is_empty() {
            self.state = State::Ready(Box::new(Ready {
                snapshot,
                inputs: found.inputs,
                issues: found.issues,
            }));
        } else {
            self.degrade(vec![
                Issue::error("The About information cannot be read").with_detail(errors.join("\n"))
            ]);
        }
        Ok(())
    }

    fn on_load_failed(&mut self, error: PanelError) {
        let issue = match &error {
            PanelError::Read { path, message } | PanelError::Parse { path, message } => {
                Issue::error("The About files cannot be read")
                    .with_path(path.clone())
                    .with_detail(message.clone())
            }
            other => {
                Issue::error("The About panel cannot be loaded").with_detail(other.to_string())
            }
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
                let mut issues = ready.issues.clone();
                issues.extend(self.features.system_info.issues());
                issues
            }
            State::NotLoaded => vec![],
        }
    }

    fn has_pending_changes(&self) -> bool {
        matches!(self.state, State::Ready(_))
            && self.features.all().iter().any(|f| f.has_pending_changes())
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        self.features
            .all()
            .iter()
            .flat_map(|f| f.pending_summary())
            .collect()
    }

    fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut errors: Vec<_> = self
            .features
            .all()
            .iter()
            .flat_map(|f| f.validate())
            .collect();
        if let State::Ready(ready) = &self.state {
            errors.extend(plan::file_errors(
                &self.features,
                &ready.snapshot,
                &ready.inputs,
            ));
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn contribution(&self) -> Result<Contribution, PanelError> {
        let ready = match &self.state {
            State::NotLoaded => return Ok(Contribution::empty()),
            State::Degraded(issues) => return Err(PanelError::Degraded(issues.clone())),
            State::Ready(ready) => ready,
        };
        self.validate().map_err(PanelError::Invalid)?;
        let mut contribution = Contribution::empty();
        if self.has_pending_changes() {
            contribution.files = plan::file_ops(&self.features, &ready.snapshot, &ready.inputs)?;
            if !contribution.files.is_empty() {
                // `networking.hostName` s'applique à chaud.
                contribution.rebuild = RebuildMode::Switch;
            }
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
mod contract;
#[cfg(test)]
mod tests;
