//! Panneau « Personnalisation » (`customization`, groupe `system`) : métier,
//! sans GTK. Remplace la partie « profil, modules, bureau, canal, mode avancé »
//! de glf-customizer ; le nom de la machine et les comptes passent aux
//! panneaux À propos et Utilisateurs (IMPL-15).
//!
//! Ce fichier **assemble** les fonctionnalités du panneau (§4.8) et
//! implémente `PanelBackend` en leur déléguant ; il ne contient pas de
//! logique métier.
//!
//! - `profile/`, `modules/`, `desktop/`, `channel/`, `advanced/` : les
//!   fonctionnalités (`domain/`, `infrastructure/`) ;
//! - `shared` : interprétation des fichiers lus ;
//! - `files` : lecture des fichiers, dans la `LoadJob` ;
//! - `plan` : du modèle aux fichiers (`customized.nix`, état durable, flake).
//!
//! Le panneau ne gère **aucun** fichier de `GLF-Apps/` : `managed_files` est
//! vide. Il écrit `customized.nix` (région `glf-customizer managed`),
//! `glf-customizer-state.nix` et, pour le canal, `flake.nix`, dans les formats
//! de glf-customizer (crate `glfos-customized`).

pub mod advanced;
pub mod channel;
pub mod desktop;
pub mod files;
pub mod modules;
mod plan;
pub mod profile;
pub mod shared;

use glfos_core::contract::{Ports, RunMode};
use glfos_panel_api::{
    Availability, ChangeDescription, Contribution, Issue, LoadJob, Loaded, PanelBackend,
    PanelDescriptor, PanelError, PanelGroup, PrivilegedHandler, ValidationError,
};

use files::Snapshot;
use shared::{interpret, Inputs, Outcome};

/// Descripteur du panneau (§4.3). Titre et mots-clés sont des msgids
/// gettext, en anglais (§8.4).
pub static DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "customization",
    title: "Customization",
    // Icône du thème Adwaita (symbolique).
    icon_name: "applications-engineering-symbolic",
    group: PanelGroup::System,
    order: 100,
    keywords: &[
        "customization",
        "profile",
        "modules",
        "applications",
        "desktop",
        "gnome",
        "plasma",
        "channel",
        "testing",
        "advanced",
    ],
    // Aucun fichier de `GLF-Apps/` : `customized.nix`, l'état durable et
    // `flake.nix` sont des fichiers partagés, écrits par régions (§4.6).
    managed_files: &[],
    legacy_files: &[],
    data_version: 1,
};

/// Convention du registre : descripteur statique.
pub fn descriptor() -> &'static PanelDescriptor {
    &DESCRIPTOR
}

/// Convention du registre : type concret du backend.
pub type Backend = CustomizationBackend;

/// Convention du registre : construction du backend avec les ports partagés.
pub fn backend(ports: &Ports) -> Backend {
    CustomizationBackend::new(ports.clone())
}

/// Convention du registre : handler des actions root (aucune : le panneau
/// n'écrit que des fichiers, appliqués par le pipeline commun).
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
    /// Fonctionnalité `profile`.
    pub profile: profile::Profile,
    /// Fonctionnalité `modules`.
    pub modules: modules::Modules,
    /// Fonctionnalité `desktop`.
    pub desktop: desktop::Desktop,
    /// Fonctionnalité `channel`.
    pub channel: channel::Channel,
    /// Fonctionnalité `advanced`.
    pub advanced: advanced::Advanced,
    // xtask:fields (cargo xtask new-feature ajoute les champs au-dessus)
}

impl Features {
    /// Toutes les fonctionnalités, dans l'ordre de déclaration.
    pub fn all(&self) -> Vec<&dyn Feature> {
        vec![
            &self.profile,
            &self.modules,
            &self.desktop,
            &self.channel,
            &self.advanced,
            // xtask:all (cargo xtask new-feature)
        ]
    }

    /// Toutes les fonctionnalités, modifiables.
    pub fn all_mut(&mut self) -> Vec<&mut dyn Feature> {
        vec![
            &mut self.profile,
            &mut self.modules,
            &mut self.desktop,
            &mut self.channel,
            &mut self.advanced,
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
    Hidden(String),
    Degraded(Vec<Issue>),
}

/// Backend du panneau `customization`.
#[derive(Debug)]
pub struct CustomizationBackend {
    ports: Ports,
    state: State,
    features: Features,
}

impl CustomizationBackend {
    /// Backend non chargé.
    pub fn new(ports: Ports) -> Self {
        CustomizationBackend {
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

    /// Cas d'usage : change de profil. Les applications repartent des
    /// préréglages du nouveau profil (comme glf-customizer). Faux si le profil
    /// n'est pas dans le catalogue.
    pub fn set_profile(&mut self, profile: &str) -> bool {
        if !self.features.profile.select(profile) {
            return false;
        }
        self.features.modules.reseed_for(profile);
        true
    }

    /// Domaines gettext des libellés des catalogues de glf-os (`glf-catalog`,
    /// `glf-advanced`) et leur dossier : à lier par l'interface, qui traduit les
    /// msgids des catalogues.
    pub fn text_domains(&self) -> Vec<(&'static str, std::path::PathBuf)> {
        let dir = &self.ports.paths.glf_customizer_catalog_dir;
        vec![
            (
                glfos_customized::catalog::CATALOG_DOMAIN,
                dir.join("locale"),
            ),
            (
                glfos_customized::advanced::ADVANCED_DOMAIN,
                dir.join("advanced-locale"),
            ),
        ]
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

impl PanelBackend for CustomizationBackend {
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
        match interpret(&snapshot) {
            Outcome::Hidden(reason) => {
                for feature in self.features.all_mut() {
                    feature.unload();
                }
                self.state = State::Hidden(reason);
            }
            Outcome::Degraded(issues) => self.degrade(issues),
            Outcome::Ready(found) => {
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
                    self.degrade(vec![Issue::error(
                        "The customization settings cannot be read",
                    )
                    .with_detail(errors.join("\n"))]);
                }
            }
        }
        Ok(())
    }

    fn on_load_failed(&mut self, error: PanelError) {
        let issue = match &error {
            PanelError::Read { path, message } | PanelError::Parse { path, message } => {
                Issue::error("The customization files cannot be read")
                    .with_path(path.clone())
                    .with_detail(message.clone())
            }
            other => Issue::error("The Customization panel cannot be loaded")
                .with_detail(other.to_string()),
        };
        self.degrade(vec![issue]);
    }

    fn availability(&self) -> Availability {
        match &self.state {
            State::NotLoaded | State::Ready(_) => Availability::Available,
            State::Hidden(reason) => Availability::Hidden(reason.clone()),
            State::Degraded(issues) => Availability::Degraded(issues.clone()),
        }
    }

    fn health(&self) -> Vec<Issue> {
        match &self.state {
            State::Degraded(issues) => issues.clone(),
            State::Ready(ready) => ready.issues.clone(),
            State::NotLoaded | State::Hidden(_) => vec![],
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
            errors.extend(plan::file_errors(&self.features, &ready.snapshot));
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn contribution(&self) -> Result<Contribution, PanelError> {
        let ready = match &self.state {
            State::NotLoaded | State::Hidden(_) => return Err(PanelError::NotLoaded),
            State::Degraded(issues) => return Err(PanelError::Degraded(issues.clone())),
            State::Ready(ready) => ready,
        };
        self.validate().map_err(PanelError::Invalid)?;
        let mut contribution = Contribution::empty();
        if self.has_pending_changes() {
            contribution.files = plan::file_ops(&self.features, &ready.snapshot, &ready.inputs)?;
            if !contribution.files.is_empty() {
                contribution.rebuild = plan::rebuild_mode(&self.features);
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
mod tests;
