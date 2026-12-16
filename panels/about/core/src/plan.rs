//! Du modèle aux fichiers : calcule la région persistante de `customized.nix`
//! et l'état durable pour le nom de la machine (§4.4). Sans E/S : les
//! fichiers ont été lus au chargement, les opérations portent leur empreinte
//! (§5.8).
//!
//! `configuration.nix` n'est jamais touché : le nom est écrit avec
//! `lib.mkForce` dans la région persistante (spec §6.7).

use glfos_customized::state::{AdvancedPatch, StatePatch};
use glfos_customized::writer::{persistent_body, plan_persistent, Edit, EditError};
use glfos_customized::{Catalog, Selection};
use std::collections::BTreeMap;

use glfos_panel_api::{
    ExpectedFile, FileOp, KeyValue, NixosPath, PanelError, StateSection, ValidationError,
};

use crate::files::{ReadFile, Snapshot};
use crate::shared::Inputs;
use crate::Features;

fn text(file: &ReadFile) -> Option<String> {
    file.content
        .as_deref()
        .map(|b| String::from_utf8_lossy(b).into_owned())
}

/// Sélection du mode avancé avec le nom choisi.
fn selection(features: &Features, inputs: &Inputs) -> Selection {
    let mut selection = inputs.state.advanced.clone();
    if let Some(id) = features.hostname.choice().entry_id() {
        match features.hostname.choice().stored() {
            Some(name) => {
                selection.values.insert(id.to_owned(), name.to_owned());
            }
            None => {
                selection.values.remove(id);
            }
        }
    }
    selection
}

fn edit(
    features: &Features,
    snapshot: &Snapshot,
    inputs: &Inputs,
) -> Result<Option<Edit>, EditError> {
    let text_assignment = inputs
        .advanced
        .as_ref()
        .and_then(|a| a.text_assignment(&selection(features, inputs)));
    // Les comptes de la région persistante sont recopiés tels quels : ils
    // appartiennent au panneau Utilisateurs.
    let body = persistent_body(
        text_assignment
            .as_ref()
            .map(|(path, value)| (path.as_str(), value.as_str())),
        &inputs.state.accounts,
    );
    plan_persistent(text(&snapshot.customized).as_deref(), body.as_deref())
}

/// Fichiers refusés avant de produire quoi que ce soit : `customized.nix` qui
/// définit `imports` hors des régions, par exemple.
pub fn file_errors(
    features: &Features,
    snapshot: &Snapshot,
    inputs: &Inputs,
) -> Vec<ValidationError> {
    if !features.hostname.choice().changed() {
        return vec![];
    }
    match edit(features, snapshot, inputs) {
        Ok(_) => vec![],
        Err(error) => vec![ValidationError::new(error.to_string()).at("hostname", "hostname")],
    }
}

/// Nouvel état durable : l'ancien (ou, à défaut, ce que `customized.nix`
/// contient), dont **seule** la clé du nom change.
fn patched_state(
    features: &Features,
    inputs: &Inputs,
) -> Result<glfos_customized::State, PanelError> {
    let mut state = inputs.state.clone();
    let choice = features.hostname.choice();
    let advanced = choice.entry_id().map(|id| AdvancedPatch {
        mode: None,
        remove: vec![id.to_owned()],
        set: choice
            .stored()
            .map(|name| [(id.to_owned(), name.to_owned())].into())
            .unwrap_or_default(),
    });
    // Catalogue vide : le panneau ne touche à aucune surcharge `glf.features`.
    let catalog = Catalog::parse(r#"{"groups":{},"profiles":{}}"#)
        .map_err(|e| PanelError::Other(format!("internal: {e}")))?;
    StatePatch {
        advanced,
        ..StatePatch::default()
    }
    .apply(&mut state, &catalog);
    Ok(state)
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
    if !features.hostname.choice().changed() {
        return Ok(ops);
    }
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
    } else if let Some(id) = features.hostname.choice().entry_id() {
        ops.push(FileOp::EditKeys {
            path: snapshot.state.path.clone(),
            section: StateSection::Advanced,
            set: features
                .hostname
                .choice()
                .stored()
                .map(|name| [(id.to_owned(), KeyValue::Text(name.to_owned()))].into())
                .unwrap_or_default(),
            remove: vec![id.to_owned()],
            expected: snapshot.state.expected.clone(),
        });
    }
    Ok(ops)
}
