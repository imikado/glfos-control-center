//! Fonctionnalité `groups` du panneau `users` (§4.8) : groupes des comptes,
//! choisis dans la liste fermée publiée par le catalogue.
//!
//! - `domain/` : groupes proposés et choisis, **sans E/S** ;
//! - `infrastructure/` : aucun adaptateur.

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::Inputs;
use domain::{GroupState, GroupsModel, Offered, Refusal};

/// Nom de la fonctionnalité.
pub const NAME: &str = "groups";

/// État de la fonctionnalité.
#[derive(Debug, Clone, Default)]
pub struct Groups {
    model: GroupsModel,
}

impl Groups {
    /// Modèle (lecture, pour le plan et les pages).
    pub fn model(&self) -> &GroupsModel {
        &self.model
    }

    /// Groupes proposés, dans l'ordre du catalogue.
    pub fn offered(&self) -> &[Offered] {
        self.model.offered()
    }

    pub(crate) fn model_mut(&mut self) -> &mut GroupsModel {
        &mut self.model
    }

    /// Cas d'usage : coche ou décoche un groupe d'un compte.
    pub fn set(&mut self, name: &str, group: &str, on: bool) -> Result<(), Refusal> {
        self.model.set(name, group, on)
    }

    /// Cas d'usage : remplace les groupes d'un compte (tout ou rien).
    pub fn set_all<'a>(
        &mut self,
        name: &str,
        groups: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), Refusal> {
        self.model.set_all(name, groups)
    }

    /// État d'une case.
    pub fn state(
        &self,
        name: &str,
        group: &str,
        created: bool,
        locked_account: bool,
    ) -> GroupState {
        self.model.state(name, group, created, locked_account)
    }
}

impl crate::Feature for Groups {
    fn name(&self) -> &'static str {
        NAME
    }

    fn load(&mut self, inputs: &Inputs) -> Result<(), String> {
        let accounts = &inputs.state.accounts;
        let editable =
            accounts
                .managed
                .keys()
                .cloned()
                .chain(inputs.system.humans().map(|u| u.name.clone()).filter(|n| {
                    inputs.system.is_declared(n) && !accounts.untracked.contains_key(n)
                }))
                .collect();
        self.model
            .load(inputs.system.clone(), &inputs.advanced, accounts, editable);
        Ok(())
    }

    fn unload(&mut self) {
        self.model.unload();
    }

    fn has_pending_changes(&self) -> bool {
        self.model.changed()
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        self.model
            .changes(&Default::default())
            .into_iter()
            .map(|(name, added, removed)| {
                let mut parts = Vec::new();
                if !added.is_empty() {
                    parts.push(format!("added {}", added.join(", ")));
                }
                if !removed.is_empty() {
                    parts.push(format!("removed {}", removed.join(", ")));
                }
                ChangeDescription::new(
                    ChangeKind::Modified,
                    format!("Groups of {name}: {}", parts.join("; ")),
                )
                .in_feature(NAME)
            })
            .collect()
    }

    fn validate(&self) -> Vec<ValidationError> {
        vec![]
    }

    fn discard(&mut self) {
        self.model.discard();
    }
}
