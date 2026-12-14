//! Panneau « Utilisateurs » (`users`, groupe `system`) : métier, sans GTK.
//! Remplace la partie « comptes » du mode avancé de glf-customizer : création
//! (mot de passe haché en root), groupes de la liste fermée du catalogue,
//! suppression avec garde-fous sur le dossier personnel.
//!
//! Ce fichier **assemble** les fonctionnalités du panneau (§4.8) et
//! implémente `PanelBackend` en leur déléguant ; il ne contient pas de
//! logique métier.
//!
//! - `accounts/`, `groups/`, `home/` : les fonctionnalités (`domain/`,
//!   `infrastructure/`) ;
//! - `shared` : interprétation des fichiers lus, vue du système ;
//! - `files` : lecture des fichiers, dans la `LoadJob` ;
//! - `plan` : du modèle aux fichiers (région persistante de `customized.nix`,
//!   état durable) et aux actions root ;
//! - `privileged` : actions root (empreintes, suppression), exécutées par le
//!   helper.
//!
//! Le panneau ne gère **aucun** fichier de `GLF-Apps/` : `managed_files` est
//! vide. `configuration.nix` n'est jamais modifié : il définit
//! `users.users.<compte>` ; les modifications passent par `customized.nix`
//! (fusion NixOS).
//!
//! Limite connue (REQ-IMPL-14-001) : l'état durable et la région persistante
//! de `customized.nix` sont partagés avec les panneaux Personnalisation et À
//! propos ; un seul de ces panneaux peut avoir des modifications en attente à
//! la fois.

pub mod accounts;
pub mod files;
pub mod groups;
pub mod home;
mod plan;
pub mod privileged;
pub mod shared;

#[cfg(test)]
mod testing;

use glfos_core::contract::{Ports, RunMode};
use glfos_panel_api::{
    Availability, ChangeDescription, Contribution, Issue, LoadJob, Loaded, PanelBackend,
    PanelDescriptor, PanelError, PanelGroup, PrivilegedHandler, ValidationError,
};
use secrecy::SecretString;

use accounts::domain::{CreateError, Undeletable};
use files::Snapshot;
use groups::domain::{GroupState, Refusal};
use shared::{interpret, Inputs, Outcome};

/// Descripteur du panneau (§4.3). Titre et mots-clés sont des msgids
/// gettext, en anglais (§8.4).
pub static DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "users",
    title: "Users",
    icon_name: "system-users-symbolic",
    group: PanelGroup::System,
    order: 800,
    keywords: &[
        "users",
        "accounts",
        "account",
        "password",
        "groups",
        "administrator",
        "home folder",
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
pub type Backend = UsersBackend;

/// Convention du registre : construction du backend avec les ports partagés.
pub fn backend(ports: &Ports) -> Backend {
    UsersBackend::new(ports.clone())
}

/// Convention du registre : handler des actions root (empreintes de mots de
/// passe, suppression de comptes).
pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>> {
    Some(Box::new(privileged::UsersHandler))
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
    /// Fonctionnalité `accounts`.
    pub accounts: accounts::Accounts,
    /// Fonctionnalité `groups`.
    pub groups: groups::Groups,
    /// Fonctionnalité `home`.
    pub home: home::Home,
    // xtask:fields (cargo xtask new-feature ajoute les champs au-dessus)
}

impl Features {
    /// Toutes les fonctionnalités, dans l'ordre de déclaration.
    pub fn all(&self) -> Vec<&dyn Feature> {
        vec![
            &self.accounts,
            &self.groups,
            &self.home,
            // xtask:all (cargo xtask new-feature)
        ]
    }

    /// Toutes les fonctionnalités, modifiables.
    pub fn all_mut(&mut self) -> Vec<&mut dyn Feature> {
        vec![
            &mut self.accounts,
            &mut self.groups,
            &mut self.home,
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

/// Backend du panneau `users`.
#[derive(Debug)]
pub struct UsersBackend {
    ports: Ports,
    state: State,
    features: Features,
}

impl UsersBackend {
    /// Backend non chargé.
    pub fn new(ports: Ports) -> Self {
        UsersBackend {
            ports,
            state: State::NotLoaded,
            features: Features::default(),
        }
    }

    /// Fonctionnalités (lecture, pour les pages).
    pub fn features(&self) -> &Features {
        &self.features
    }

    /// Fonctionnalités (cas d'usage de chacune, pour les pages).
    pub fn features_mut(&mut self) -> &mut Features {
        &mut self.features
    }

    /// Le panneau est chargé et lisible : les pages peuvent s'afficher.
    pub fn is_ready(&self) -> bool {
        matches!(self.state, State::Ready(_))
    }

    /// Domaine gettext des libellés des groupes (`glf-advanced`) et son
    /// dossier : à lier par l'interface.
    pub fn text_domain(&self) -> (&'static str, std::path::PathBuf) {
        (
            glfos_customized::advanced::ADVANCED_DOMAIN,
            self.ports
                .paths
                .glf_customizer_catalog_dir
                .join("advanced-locale"),
        )
    }

    /// Cas d'usage : crée un compte (effectif à l'application). Le mot de
    /// passe reste un `SecretString` jusqu'à l'entrée standard du helper.
    pub fn create_account(
        &mut self,
        name: &str,
        description: &str,
        admin: bool,
        password: SecretString,
    ) -> Result<(), CreateError> {
        self.features
            .accounts
            .create(name, description, admin, password)?;
        self.features.groups.model_mut().track(name);
        Ok(())
    }

    /// Cas d'usage : annule la création d'un compte.
    pub fn cancel_account_creation(&mut self, name: &str) -> bool {
        let cancelled = self.features.accounts.cancel_creation(name);
        if cancelled {
            self.features.groups.model_mut().untrack(name);
        }
        cancelled
    }

    /// Cas d'usage : supprime un compte créé ici ; `delete_home` : efface
    /// aussi son dossier personnel (si toutes les gardes du helper tiennent).
    pub fn delete_account(&mut self, name: &str, delete_home: bool) -> Result<(), Undeletable> {
        self.features.accounts.delete(name)?;
        self.features.home.decisions_mut().decide(name, delete_home);
        Ok(())
    }

    /// Cas d'usage : annule la suppression d'un compte.
    pub fn keep_account(&mut self, name: &str) {
        if self.features.accounts.keep(name) {
            self.features.home.decisions_mut().forget(name);
        }
    }

    /// Cas d'usage : coche ou décoche un groupe d'un compte.
    pub fn set_account_group(&mut self, name: &str, group: &str, on: bool) -> Result<(), Refusal> {
        self.features.groups.set(name, group, on)
    }

    /// Cas d'usage : remplace les groupes d'un compte (tout ou rien).
    pub fn set_account_groups<'a>(
        &mut self,
        name: &str,
        groups: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), Refusal> {
        self.features.groups.set_all(name, groups)
    }

    /// État de la case d'un groupe pour un compte (lignes de la page).
    pub fn group_state(&self, name: &str, group: &str) -> GroupState {
        let accounts = &self.features.accounts;
        self.features.groups.state(
            name,
            group,
            accounts.created(name).is_some(),
            accounts.model().deleted().contains(name),
        )
    }

    /// Un dossier personnel à effacer sera gardé : l'application part en
    /// `boot`, le compte existe jusqu'au redémarrage.
    pub fn home_deletion_deferred(&self) -> bool {
        self.features.home.decisions().deferred()
    }

    fn degrade(&mut self, issues: Vec<Issue>) {
        for feature in self.features.all_mut() {
            feature.unload();
        }
        self.state = State::Degraded(issues);
    }
}

impl PanelBackend for UsersBackend {
    fn descriptor(&self) -> &'static PanelDescriptor {
        &DESCRIPTOR
    }

    fn load_job(&self) -> LoadJob {
        let fs = self.ports.fs.clone();
        let paths = self.ports.paths.clone();
        let users = self.ports.users.clone();
        let mode = self.ports.mode;
        Box::new(move || {
            let snapshot = match mode {
                RunMode::Demo => files::demo_snapshot(&paths)?,
                RunMode::System => files::read_snapshot(fs.as_ref(), &paths, users.as_ref())?,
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
                    self.degrade(vec![Issue::error("The user accounts cannot be read")
                        .with_detail(errors.join("\n"))]);
                }
            }
        }
        Ok(())
    }

    fn on_load_failed(&mut self, error: PanelError) {
        let issue = match &error {
            PanelError::Read { path, message } | PanelError::Parse { path, message } => {
                Issue::error("The user accounts cannot be read")
                    .with_path(path.clone())
                    .with_detail(message.clone())
            }
            other => {
                Issue::error("The Users panel cannot be loaded").with_detail(other.to_string())
            }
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
            State::NotLoaded | State::Hidden(_) => return Ok(Contribution::empty()),
            State::Degraded(issues) => return Err(PanelError::Degraded(issues.clone())),
            State::Ready(ready) => ready,
        };
        self.validate().map_err(PanelError::Invalid)?;
        let mut contribution = Contribution::empty();
        if self.has_pending_changes() {
            contribution.files = plan::file_ops(&self.features, &ready.snapshot, &ready.inputs)?;
            (contribution.actions, contribution.secrets) = plan::actions(&self.features)?;
            contribution.rebuild = plan::rebuild_mode(&ready.inputs);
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
