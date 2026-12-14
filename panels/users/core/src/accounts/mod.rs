//! Fonctionnalité `accounts` du panneau `users` (§4.8) : liste des comptes
//! humains, création (mot de passe haché en root) et suppression.
//!
//! - `domain/` : entités, validations, garde-fous, **sans E/S** ;
//! - `infrastructure/` : aucun adaptateur propre (les actions root sont dans
//!   `crate::privileged`, exécutées par le helper).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};
use secrecy::SecretString;

use crate::shared::Inputs;
use domain::{
    AccountRow, AccountsModel, CreateError, NameProblem, NewAccount, PasswordProblem, Undeletable,
};

/// Nom de la fonctionnalité.
pub const NAME: &str = "accounts";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default)]
pub struct Accounts {
    model: AccountsModel,
}

impl Accounts {
    /// Modèle (lecture, pour les pages).
    pub fn model(&self) -> &AccountsModel {
        &self.model
    }

    /// Lignes de la liste.
    pub fn rows(&self) -> Vec<AccountRow> {
        self.model.rows()
    }

    /// Problème d'un identifiant saisi.
    pub fn name_problem(&self, name: &str) -> Option<NameProblem> {
        self.model.name_problem(name)
    }

    /// Problème d'un mot de passe saisi.
    pub fn password_problem(&self, password: &str) -> Option<PasswordProblem> {
        domain::password_problem(password)
    }

    /// Compte à créer (lecture).
    pub fn created(&self, name: &str) -> Option<&NewAccount> {
        self.model.created().get(name)
    }

    /// Un compte peut-il être supprimé ?
    pub fn deletable(&self, name: &str) -> Result<(), Undeletable> {
        self.model.deletable(name)
    }

    pub(crate) fn create(
        &mut self,
        name: &str,
        description: &str,
        admin: bool,
        password: SecretString,
    ) -> Result<(), CreateError> {
        self.model.create(name, description, admin, password)
    }

    pub(crate) fn cancel_creation(&mut self, name: &str) -> bool {
        self.model.cancel_creation(name)
    }

    pub(crate) fn delete(&mut self, name: &str) -> Result<(), Undeletable> {
        self.model.delete(name)
    }

    pub(crate) fn keep(&mut self, name: &str) -> bool {
        self.model.keep(name)
    }
}

impl crate::Feature for Accounts {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        self.model
            .load(inputs.system.clone(), &inputs.state.accounts);
        Ok(())
    }

    fn unload(&mut self) {
        self.model.unload();
    }

    fn has_pending_changes(&self) -> bool {
        self.model.changed()
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let created = self.model.created().iter().map(|(name, account)| {
            let summary = if account.admin {
                format!("Administrator account {name} created")
            } else {
                format!("Account {name} created")
            };
            ChangeDescription::new(ChangeKind::Added, summary)
        });
        let deleted = self.model.deleted().iter().map(|name| {
            ChangeDescription::new(ChangeKind::Removed, format!("Account {name} deleted"))
        });
        created.chain(deleted).map(|c| c.in_feature(NAME)).collect()
    }

    fn validate(&self) -> Vec<ValidationError> {
        // Les entrées sont validées à la création ; on revérifie ici au cas où
        // le système aurait changé entre la création et l'application.
        self.model
            .created()
            .keys()
            .filter_map(|name| {
                self.model
                    .name_problem_for_created(name)
                    .map(|problem| ValidationError::new(problem.message()).at(NAME, name.clone()))
            })
            .collect()
    }

    fn discard(&mut self) {
        self.model.discard();
    }
}
