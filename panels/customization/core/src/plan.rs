//! Du modèle aux fichiers : calcule `customized.nix`, `glf-customizer-state.nix`
//! et `flake.nix` pour l'état courant des fonctionnalités (§4.4). Sans E/S :
//! les fichiers ont été lus au chargement, les opérations portent leur
//! empreinte (§5.8).

use glfos_customized::state::{render_state, State};
use glfos_customized::state::{AdvancedPatch, StatePatch};
use glfos_customized::writer::{plan_managed, Edit, EditError, ManagedInput};
use glfos_customized::AdvancedCatalog;
use glfos_nix::flake;
use glfos_panel_api::{FileOp, PanelError, RebuildMode, ValidationError};

use crate::files::{ReadFile, Snapshot};
use crate::shared::Inputs;
use crate::{Feature, Features};

fn invalid(feature: &str, message: String) -> ValidationError {
    ValidationError::new(message).at(feature, feature)
}

fn text(file: &ReadFile) -> Option<String> {
    file.content
        .as_deref()
        .map(|b| String::from_utf8_lossy(b).into_owned())
}

/// Ce que `customized.nix` doit contenir pour l'état courant.
fn managed_edit(features: &Features, snapshot: &Snapshot) -> Result<Edit, EditError> {
    let overrides = features.modules.set().overrides_for_write();
    let advanced = features.advanced.choices().assignments();
    let input = ManagedInput {
        profile: features.profile.choice().current(),
        desktop: features.desktop.choice().current(),
        overrides: &overrides,
        advanced: &advanced,
    };
    plan_managed(text(&snapshot.customized).as_deref(), &input)
}

/// Fichiers refusés avant de produire quoi que ce soit : `customized.nix` qui
/// ne se lit pas ou définit `config`, canal impossible à écrire.
pub fn file_errors(features: &Features, snapshot: &Snapshot) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    if features.profile.has_pending_changes()
        || features.modules.has_pending_changes()
        || features.desktop.has_pending_changes()
        || features.advanced.has_pending_changes()
    {
        if let Err(error) = managed_edit(features, snapshot) {
            errors.push(invalid("customization", error.to_string()));
        }
    }
    if let Some(target) = features.channel.choice().target() {
        let result = match text(&snapshot.flake) {
            Some(source) => flake::rewrite_channel(&source, target).map_err(|e| e.to_string()),
            None => Err("flake.nix is missing".to_owned()),
        };
        if let Err(error) = result {
            errors.push(invalid("channel", error));
        }
    }
    errors
}

/// Nouvel état durable : l'ancien état (ou, à défaut, ce que `customized.nix`
/// contient), dont **seules** les clés de ce panneau changent.
pub fn patched_state(features: &Features, inputs: &Inputs) -> State {
    let mut state = inputs.state.clone();
    let advanced = features.advanced.choices();
    let advanced_patch = advanced.catalog().map(|catalog| AdvancedPatch {
        mode: advanced.current().mode,
        // Les entrées `enum` du catalogue courant sont remplacées, les autres
        // clés (nom de la machine, comptes, entrées plus récentes) gardées.
        remove: enum_ids(catalog),
        set: advanced.current().values.clone(),
    });
    StatePatch {
        profile: Some(features.profile.choice().current().to_owned()),
        desktop: Some(features.desktop.choice().current().to_owned()),
        overrides: Some(features.modules.set().overrides_for_write()),
        advanced: advanced_patch,
    }
    .apply(&mut state, &inputs.catalog);
    state
}

fn enum_ids(catalog: &AdvancedCatalog) -> Vec<String> {
    catalog
        .entries
        .iter()
        .filter(|e| e.setting().is_some())
        .map(|e| e.id.clone())
        .collect()
}

/// Mode de reconstruction : `boot` pour un changement de bureau, de canal ou
/// d'une entrée `boot` du mode avancé (ne s'applique pas à chaud sur la
/// session en cours), sinon `switch`.
pub fn rebuild_mode(features: &Features) -> RebuildMode {
    if features.desktop.has_pending_changes()
        || features.channel.has_pending_changes()
        || features.advanced.choices().boot_required()
    {
        RebuildMode::Boot
    } else {
        RebuildMode::Switch
    }
}

/// Opérations sur les fichiers pour l'état courant.
pub fn file_ops(
    features: &Features,
    snapshot: &Snapshot,
    inputs: &Inputs,
) -> Result<Vec<FileOp>, PanelError> {
    let mut ops = Vec::new();
    let managed_changed = features.profile.has_pending_changes()
        || features.modules.has_pending_changes()
        || features.desktop.has_pending_changes()
        || features.advanced.has_pending_changes();
    if managed_changed {
        let edit =
            managed_edit(features, snapshot).map_err(|e| PanelError::Other(e.to_string()))?;
        let file = &snapshot.customized;
        ops.push(match edit {
            Edit::Region { region, body } => FileOp::EditRegion {
                path: file.path.clone(),
                region: region.to_owned(),
                content: body,
                expected: file.expected.clone(),
            },
            Edit::Whole(content) => FileOp::Write {
                path: file.path.clone(),
                content,
                expected: file.expected.clone(),
            },
        });
        ops.push(FileOp::Write {
            path: snapshot.state.path.clone(),
            content: render_state(&patched_state(features, inputs)),
            expected: snapshot.state.expected.clone(),
        });
    }
    if let Some(target) = features.channel.choice().target() {
        let source = text(&snapshot.flake)
            .ok_or_else(|| PanelError::Other("flake.nix is missing".to_owned()))?;
        let rewritten = flake::rewrite_channel(&source, target)
            .map_err(|e| PanelError::Other(e.to_string()))?;
        if let Some(content) = rewritten {
            ops.push(FileOp::Write {
                path: snapshot.flake.path.clone(),
                content,
                expected: snapshot.flake.expected.clone(),
            });
        }
    }
    Ok(ops)
}
