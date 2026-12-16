//! Du modèle aux fichiers et aux actions : calcule la région persistante de
//! `customized.nix`, l'état durable, les actions root et les secrets pour
//! l'état courant des fonctionnalités (§4.4). Sans E/S : les fichiers ont été
//! lus au chargement, les opérations portent leur empreinte (§5.8).
//!
//! Le nom de la machine, qui partage la région persistante avec les comptes,
//! est recopié tel quel : il appartient au panneau À propos.

use glfos_customized::accounts::{Accounts, ManagedAccount, ACCOUNTS_KEY, GROUPS_PREFIX};
use glfos_customized::state::{AdvancedPatch, StatePatch};
use glfos_customized::writer::{persistent_body, plan_persistent, Edit, EditError};
use glfos_customized::Catalog;
use std::collections::BTreeMap;

use glfos_panel_api::{
    ExpectedFile, FileOp, KeyValue, NixosPath, PanelError, RebuildMode, Secret, StateSection,
    ValidationError,
};

use crate::files::{ReadFile, Snapshot};
use crate::privileged::{Removal, UserAction};
use crate::shared::Inputs;
use crate::Features;

fn text(file: &ReadFile) -> Option<String> {
    file.content
        .as_deref()
        .map(|b| String::from_utf8_lossy(b).into_owned())
}

/// Comptes à écrire pour l'état courant : comptes gérés gardés (sauf les
/// supprimés), comptes créés, groupes ajoutés aux comptes existants. Un
/// groupe qui n'est plus proposé n'est pas écrit.
pub fn planned_accounts(features: &Features, inputs: &Inputs) -> Accounts {
    let accounts = features.accounts.model();
    let groups = features.groups.model();
    let mut out = Accounts {
        untracked: inputs.state.accounts.untracked.clone(),
        ..Accounts::default()
    };
    for (name, account) in accounts.managed() {
        if accounts.deleted().contains(name) {
            continue;
        }
        out.managed.insert(
            name.clone(),
            ManagedAccount {
                groups: groups.writable(name),
                ..account.clone()
            },
        );
    }
    for (name, account) in accounts.created() {
        out.managed.insert(
            name.clone(),
            ManagedAccount {
                description: account.description.clone(),
                admin: account.admin,
                groups: groups.writable(name),
            },
        );
    }
    for (name, set) in groups.all_writable() {
        let existing = accounts.is_editable_existing(name.as_str())
            && inputs.system.is_human(&name)
            && !out.managed.contains_key(&name)
            && !out.untracked.contains_key(&name);
        if existing && !set.is_empty() {
            out.extra_groups.insert(name, set);
        }
    }
    out
}

fn edit(
    features: &Features,
    snapshot: &Snapshot,
    inputs: &Inputs,
) -> Result<Option<Edit>, EditError> {
    // Le nom de la machine est recopié : il appartient au panneau À propos.
    let hostname = inputs.advanced.text_assignment(&inputs.state.advanced);
    let body = persistent_body(
        hostname
            .as_ref()
            .map(|(path, value)| (path.as_str(), value.as_str())),
        &planned_accounts(features, inputs),
    );
    plan_persistent(text(&snapshot.customized).as_deref(), body.as_deref())
}

/// Fichiers refusés avant de produire quoi que ce soit : `customized.nix` qui
/// définit `imports` hors des régions, ou n'est pas compris.
pub fn file_errors(
    features: &Features,
    snapshot: &Snapshot,
    inputs: &Inputs,
) -> Vec<ValidationError> {
    if !has_changes(features) {
        return vec![];
    }
    match edit(features, snapshot, inputs) {
        Ok(_) => vec![],
        Err(error) => {
            vec![ValidationError::new(error.to_string()).at("accounts", "customized.nix")]
        }
    }
}

fn has_changes(features: &Features) -> bool {
    use crate::Feature;
    features.accounts.has_pending_changes() || features.groups.has_pending_changes()
}

/// Nouvel état durable : l'ancien (ou, à défaut, ce que `customized.nix`
/// contient), dont **seules** les clés des comptes changent.
fn patched_state(
    features: &Features,
    inputs: &Inputs,
) -> Result<glfos_customized::State, PanelError> {
    let mut state = inputs.state.clone();
    let remove = inputs
        .state
        .advanced
        .values
        .keys()
        .filter(|k| k.as_str() == ACCOUNTS_KEY || k.starts_with(GROUPS_PREFIX))
        .cloned()
        .collect();
    // Catalogue vide : le panneau ne touche à aucune surcharge `glf.features`.
    let catalog = Catalog::parse(r#"{"groups":{},"profiles":{}}"#)
        .map_err(|e| PanelError::Other(format!("internal: {e}")))?;
    StatePatch {
        advanced: Some(AdvancedPatch {
            mode: None,
            remove,
            set: planned_accounts(features, inputs).durable_values(),
        }),
        ..StatePatch::default()
    }
    .apply(&mut state, &catalog);
    Ok(state)
}

/// Mode de reconstruction : celui que le catalogue publie pour les comptes.
pub fn rebuild_mode(inputs: &Inputs) -> RebuildMode {
    if inputs.advanced.accounts_need_boot() {
        RebuildMode::Boot
    } else {
        RebuildMode::Switch
    }
}

/// Toutes les clés de l'état voulu, quand `glf-customizer-state.nix` est
/// absent : l'état vient alors de `customized.nix` et un delta perdrait les
/// autres clés (ANS-REQ-IMPL-14-001-INTEG-00).
fn full_state_ops(
    path: &NixosPath,
    expected: &ExpectedFile,
    state: &glfos_customized::State,
) -> Vec<FileOp> {
    let mut root = BTreeMap::new();
    if let Some(profile) = &state.profile {
        root.insert("profile".to_owned(), KeyValue::Text(profile.clone()));
    }
    if let Some(desktop) = &state.desktop {
        root.insert("desktop".to_owned(), KeyValue::Text(desktop.clone()));
    }
    let overrides: BTreeMap<String, KeyValue> = state
        .overrides
        .iter()
        .map(|(key, on)| (key.clone(), KeyValue::Bool(*on)))
        .collect();
    let mut advanced: BTreeMap<String, KeyValue> = state
        .advanced
        .values
        .iter()
        .map(|(key, value)| (key.clone(), KeyValue::Text(value.clone())))
        .collect();
    if let Some(mode) = state.advanced.mode {
        advanced.insert("mode".to_owned(), KeyValue::Bool(mode));
    }
    [
        (StateSection::Root, root),
        (StateSection::Overrides, overrides),
        (StateSection::Advanced, advanced),
    ]
    .into_iter()
    .filter(|(_, set)| !set.is_empty())
    .map(|(section, set)| FileOp::EditKeys {
        path: path.clone(),
        section,
        set,
        remove: vec![],
        expected: expected.clone(),
    })
    .collect()
}

/// Opérations sur les fichiers pour l'état courant.
pub fn file_ops(
    features: &Features,
    snapshot: &Snapshot,
    inputs: &Inputs,
) -> Result<Vec<FileOp>, PanelError> {
    let mut ops = Vec::new();
    let planned = edit(features, snapshot, inputs).map_err(|e| PanelError::Other(e.to_string()))?;
    let file = &snapshot.customized;
    match planned {
        Some(Edit::Region { region, body }) => ops.push(FileOp::EditRegion {
            path: file.path.clone(),
            region: region.to_owned(),
            content: body,
            expected: file.expected.clone(),
        }),
        Some(Edit::Whole(content)) => ops.push(FileOp::Write {
            path: file.path.clone(),
            content,
            expected: file.expected.clone(),
        }),
        None => {}
    }
    if snapshot.state.content.is_none() {
        ops.extend(full_state_ops(
            &snapshot.state.path,
            &snapshot.state.expected,
            &patched_state(features, inputs)?,
        ));
    } else {
        ops.push(FileOp::EditKeys {
            path: snapshot.state.path.clone(),
            section: StateSection::Advanced,
            set: planned_accounts(features, inputs)
                .durable_values()
                .into_iter()
                .map(|(key, value)| (key, KeyValue::Text(value)))
                .collect(),
            remove: inputs
                .state
                .advanced
                .values
                .keys()
                .filter(|k| k.as_str() == ACCOUNTS_KEY || k.starts_with(GROUPS_PREFIX))
                .cloned()
                .collect(),
            expected: snapshot.state.expected.clone(),
        });
    }
    Ok(ops)
}

/// Actions root et secrets : empreintes des comptes à créer, suppressions.
pub fn actions(features: &Features) -> Result<(Vec<serde_json::Value>, Vec<Secret>), PanelError> {
    let accounts = features.accounts.model();
    let homes = features.home.decisions();
    let mut actions = Vec::new();
    let mut secrets = Vec::new();
    for (name, account) in accounts.created() {
        let id = UserAction::password_secret_id(name).map_err(PanelError::Other)?;
        actions.push(
            UserAction::PrepareAccount {
                name: name.clone(),
                secret: id.clone(),
            }
            .to_value(),
        );
        secrets.push(Secret::new(id, account.password()));
    }
    if !accounts.deleted().is_empty() {
        let removals = accounts
            .deleted()
            .iter()
            .map(|name| Removal {
                name: name.clone(),
                delete_home: homes.deletes_home(name),
            })
            .collect();
        actions.push(UserAction::ReleaseAccounts { accounts: removals }.to_value());
        actions.push(
            UserAction::FinishRemovals {
                names: accounts.deleted().iter().cloned().collect(),
            }
            .to_value(),
        );
    }
    Ok((actions, secrets))
}
