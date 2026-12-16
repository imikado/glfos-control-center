//! Étape 7 de §5.1 : revalidation complète en root. Le helper ne fait pas
//! confiance à l'interface (§5.2).
//!
//! Dans l'ordre :
//! 1. sous-commande, liste blanche dérivée du registre, cohérence par
//!    fichier, `data_version` de chaque panneau ;
//! 2. actions confiées au `PrivilegedHandler` de leur panneau (un refus fait
//!    échouer tout le plan), phase conforme à la sous-commande ;
//! 3. lecture des fichiers visés **sans suivre de lien** et comparaison aux
//!    empreintes attendues : une seule différence, et rien n'est écrit
//!    (code `3`, §5.8) ;
//! 4. calcul en mémoire du contenu final de chaque fichier ;
//! 5. `GLF-Apps/default.nix` recalculé depuis le registre et import
//!    `./GLF-Apps` présent ; `nix-instantiate --parse` des `.nix`, JSON des
//!    `.json` ; schéma du flake connu si `flake.nix` change ; `/etc/nixos`
//!    sous git refusé si un fichier est créé (§4.6).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use glfos_core::entity::{ApplyRequest, HelperCommand, HelperExit};
use glfos_core::usecase::{
    check_consistency, check_content, index_modules, CUSTOM_CONFIG_DEFAULT, FLAKE_NIX,
    GLF_APPS_IMPORT, GLF_APPS_INDEX, STAGED_FILES,
};
use glfos_panel_api::{
    EventSink, ExpectedFile, FileOp, NixosPath, Phase, PrivilegedAction, RebuildMode, SecretStore,
    GLF_APPS_DIR,
};

use crate::context::Context;
use crate::outcome::{reason, Outcome};

/// Changement d'un fichier de `/etc/nixos`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Chemin relatif à `/etc/nixos`.
    pub path: NixosPath,
    /// Chemin réel.
    pub real: PathBuf,
    /// Contenu actuel (`None` : absent).
    pub before: Option<Vec<u8>>,
    /// Contenu final (`None` : supprimé).
    pub after: Option<Vec<u8>>,
}

impl FileChange {
    /// Fichier confié à glf-update par le dossier préparé (§5.1).
    pub fn is_staged(&self) -> bool {
        STAGED_FILES.contains(&self.path.as_str())
    }

    /// Fichier de la zone réservée `customConfig/GLF-Apps/` (§4.6).
    pub fn in_glf_apps(&self) -> bool {
        self.path.is_under(GLF_APPS_DIR)
    }
}

/// Action root validée par le handler de son panneau.
pub struct ParsedAction {
    /// Panneau émetteur.
    pub panel: String,
    /// Action.
    pub action: Box<dyn PrivilegedAction>,
}

impl std::fmt::Debug for ParsedAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParsedAction")
            .field("panel", &self.panel)
            .field("action", &self.action.describe())
            .finish()
    }
}

/// Fichier visé par le plan, avec l'état attendu (revérifié après une attente).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// Chemin relatif.
    pub path: NixosPath,
    /// Chemin réel.
    pub real: PathBuf,
    /// État attendu.
    pub expected: ExpectedFile,
}

/// Plan revalidé, prêt à être appliqué.
#[derive(Debug)]
pub struct Prepared {
    /// Fichiers dont le contenu change, triés par chemin.
    pub changes: Vec<FileChange>,
    /// Tous les fichiers visés et leur état attendu.
    pub checked: Vec<Checked>,
    /// Actions validées, dans l'ordre du plan.
    pub actions: Vec<ParsedAction>,
    /// Mode de reconstruction.
    pub rebuild: RebuildMode,
    /// Panneaux du plan.
    pub panels: Vec<String>,
}

impl Prepared {
    /// Contenu final d'un fichier (après le plan), ou `None` s'il n'est pas changé.
    pub fn change(&self, path: &str) -> Option<&FileChange> {
        self.changes.iter().find(|c| c.path.as_str() == path)
    }

    /// Actions d'une phase.
    pub fn actions_of(&self, phase: Phase) -> impl Iterator<Item = &ParsedAction> {
        self.actions
            .iter()
            .filter(move |a| a.action.phase() == phase)
    }
}

fn invalid(message: impl Into<String>) -> Outcome {
    Outcome::refused(HelperExit::Refused, reason::INVALID_PLAN, message)
}

/// Lit un fichier sans l'analyser s'il dépasse la taille maximale (celle du
/// plan, §5.8) : la taille est vue avant la lecture (BUG-INTEG-00-005).
fn read_bounded(ctx: &Context, real: &Path, label: &str) -> Result<Option<Vec<u8>>, Outcome> {
    let max = ctx.settings.limits.max_plan_bytes as u64;
    let too_large = |len: u64| {
        invalid(format!(
            "{label}: file is too large ({len} bytes, limit {max})"
        ))
    };
    let unreadable = |e: String| {
        Outcome::refused(
            HelperExit::Refused,
            reason::NOT_ALLOWED,
            format!("{label}: cannot be read safely: {e}"),
        )
    };
    if let Some(info) = ctx
        .ports
        .fs
        .metadata(real)
        .map_err(|e| unreadable(e.to_string()))?
    {
        if info.len > max {
            return Err(too_large(info.len));
        }
    }
    let content = ctx
        .ports
        .fs
        .read(real)
        .map_err(|e| unreadable(e.to_string()))?;
    match content {
        Some(bytes) if bytes.len() as u64 > max => Err(too_large(bytes.len() as u64)),
        other => Ok(other),
    }
}

/// Fichier en cours de calcul.
struct Entry {
    real: PathBuf,
    before: Option<Vec<u8>>,
    current: Option<Vec<u8>>,
}

fn text<'a>(path: &NixosPath, bytes: &'a Option<Vec<u8>>) -> Result<&'a str, Outcome> {
    let bytes = bytes
        .as_deref()
        .ok_or_else(|| invalid(format!("{path}: file is missing")))?;
    std::str::from_utf8(bytes).map_err(|_| invalid(format!("{path}: not valid UTF-8")))
}

/// Applique une opération au contenu courant d'un fichier, en mémoire.
fn apply_op(
    ctx: &Context,
    op: &FileOp,
    current: &Option<Vec<u8>>,
) -> Result<Option<Vec<u8>>, Outcome> {
    let path = op.path();
    let edit = |r: Result<String, String>| {
        r.map(|s| Some(s.into_bytes()))
            .map_err(|e| invalid(format!("{path}: {e}")))
    };
    match op {
        FileOp::Write { content, .. } => Ok(Some(content.clone().into_bytes())),
        FileOp::Delete { .. } => Ok(None),
        FileOp::EditRegion {
            region, content, ..
        } => edit(
            ctx.editor
                .replace_region(text(path, current)?, region, content),
        ),
        FileOp::AddImport { import, .. } => {
            edit(ctx.editor.add_import(text(path, current)?, import))
        }
        FileOp::RemoveImport { import, .. } => {
            edit(ctx.editor.remove_import(text(path, current)?, import))
        }
        FileOp::RemoveBlock { block, .. } => {
            edit(ctx.editor.remove_block(text(path, current)?, block))
        }
        FileOp::EditKeys {
            section,
            set,
            remove,
            ..
        } => {
            // Fichier absent : état vide.
            let source = match current {
                None => "",
                Some(_) => text(path, current)?,
            };
            edit(ctx.editor.edit_keys(source, *section, set, remove))
        }
    }
}

/// Revalide la requête. `log` reçoit le détail (une ligne par refus).
pub fn revalidate(
    ctx: &Context,
    command: HelperCommand,
    request: &ApplyRequest,
    secrets: &SecretStore,
    log: &mut dyn EventSink,
) -> Result<Prepared, Outcome> {
    let plan = &request.plan;
    if request.command != command {
        return Err(invalid(format!(
            "the request is for {:?}, the helper was started with {:?}",
            request.command.as_str(),
            command.as_str()
        )));
    }

    // 1. Liste blanche, cohérence, versions.
    let whitelist = ctx.whitelist();
    whitelist
        .check_plan(plan)
        .map_err(|e| Outcome::refused(HelperExit::Refused, reason::NOT_ALLOWED, e.to_string()))?;
    check_consistency(plan).map_err(|e| invalid(e.to_string()))?;
    for panel in &plan.panels {
        // Invariant : check_plan a refusé les panneaux inconnus ayant des
        // fichiers ; un panneau sans fichier est vérifié ici.
        let descriptor = whitelist.descriptor(&panel.panel).ok_or_else(|| {
            Outcome::refused(
                HelperExit::Refused,
                reason::NOT_ALLOWED,
                format!("unknown panel {:?}", panel.panel),
            )
        })?;
        if descriptor.data_version != panel.data_version {
            return Err(invalid(format!(
                "panel {}: data_version {} differs from the helper's {} (§8.8)",
                panel.panel, panel.data_version, descriptor.data_version
            )));
        }
    }
    if plan.rebuild == RebuildMode::None && plan.file_op_count() > 0 {
        return Err(invalid("file changes need a rebuild"));
    }

    // 2. Actions.
    let mut actions = Vec::new();
    for panel in &plan.panels {
        for value in &panel.actions {
            let handler = ctx.handler(&panel.panel).ok_or_else(|| {
                Outcome::refused(
                    HelperExit::Refused,
                    reason::ACTION_REFUSED,
                    format!("panel {} has no privileged actions", panel.panel),
                )
            })?;
            let action = handler.parse(value, secrets).map_err(|refusal| {
                Outcome::refused(
                    HelperExit::Refused,
                    reason::ACTION_REFUSED,
                    refusal.to_string(),
                )
            })?;
            let phase_ok = match command {
                HelperCommand::Apply => action.phase() != Phase::Immediate,
                HelperCommand::Immediate => action.phase() == Phase::Immediate,
            };
            if !phase_ok {
                return Err(Outcome::refused(
                    HelperExit::Refused,
                    reason::ACTION_REFUSED,
                    format!(
                        "panel {}: action {:?} has phase {:?}, not allowed in {:?}",
                        panel.panel,
                        action.describe(),
                        action.phase(),
                        command.as_str()
                    ),
                ));
            }
            actions.push(ParsedAction {
                panel: panel.panel.clone(),
                action,
            });
        }
    }

    // 3. Lecture et empreintes.
    let paths = &ctx.ports.paths;
    let mut entries: BTreeMap<NixosPath, Entry> = BTreeMap::new();
    let mut checked = Vec::new();
    let mut stale = Vec::new();
    for op in plan.all_file_ops() {
        let path = op.path();
        if entries.contains_key(path) {
            continue;
        }
        let real = paths.nixos_file(path);
        let before = read_bounded(ctx, &real, &path.to_string())?;
        if !op.expected().matches(before.as_deref()) {
            stale.push(path.to_string());
        }
        checked.push(Checked {
            path: path.clone(),
            real: real.clone(),
            expected: op.expected().clone(),
        });
        entries.insert(
            path.clone(),
            Entry {
                real,
                current: before.clone(),
                before,
            },
        );
    }
    if !stale.is_empty() {
        for path in &stale {
            log.log(&format!("changed since it was read: {path}"));
        }
        return Err(Outcome::refused(
            HelperExit::Conflict,
            reason::STALE_FILE,
            format!("files changed since they were read: {}", stale.join(", ")),
        ));
    }

    // 4. Contenu final : opérations des panneaux, puis du socle.
    let ops = plan
        .panels
        .iter()
        .flat_map(|p| p.files.iter())
        .chain(plan.wiring.iter());
    for op in ops {
        // Invariant : chaque chemin a été inséré à l'étape 3.
        let Some(entry) = entries.get_mut(op.path()) else {
            return Err(Outcome::internal("file entry missing"));
        };
        entry.current = apply_op(ctx, op, &entry.current)?;
        if entry
            .current
            .as_ref()
            .is_some_and(|c| c.len() > ctx.settings.limits.max_plan_bytes)
        {
            return Err(invalid(format!(
                "{}: resulting file is too large",
                op.path()
            )));
        }
    }

    // 5. Socle, syntaxe, schéma du flake.
    let touches_glf_apps = entries.keys().any(|p| p.is_under(GLF_APPS_DIR));
    if touches_glf_apps {
        check_wiring_result(ctx, &entries)?;
    }
    let mut changes = Vec::new();
    for (path, entry) in entries {
        if entry.before == entry.current {
            continue;
        }
        if let Some(after) = &entry.current {
            let content = std::str::from_utf8(after)
                .map_err(|_| invalid(format!("{path}: not valid UTF-8")))?;
            check_content(path.as_str(), content, ctx.ports.nix.as_ref())
                .map_err(|e| invalid(format!("{path}: {e}")))?;
        }
        if path.as_str() == FLAKE_NIX {
            let supported = |c: &Option<Vec<u8>>| {
                c.as_deref()
                    .and_then(|b| std::str::from_utf8(b).ok())
                    .is_some_and(|s| ctx.editor.flake_schema_supported(s))
            };
            if !supported(&entry.before) || !supported(&entry.current) {
                return Err(invalid(
                    "flake.nix has an unknown GLF-FLAKE-SCHEMA: update GLF OS first",
                ));
            }
        }
        changes.push(FileChange {
            path,
            real: entry.real,
            before: entry.before,
            after: entry.current,
        });
    }
    let creates = changes
        .iter()
        .any(|c| c.before.is_none() && c.after.is_some());
    if creates {
        let git = ctx
            .ports
            .fs
            .metadata(&paths.etc_nixos.join(".git"))
            .map_err(|e| invalid(e.to_string()))?;
        if git.is_some() {
            return Err(invalid(
                "/etc/nixos is a git repository: new files would be ignored by the flake",
            ));
        }
    }

    Ok(Prepared {
        changes,
        checked,
        actions,
        rebuild: plan.rebuild,
        panels: plan.panels.iter().map(|p| p.panel.clone()).collect(),
    })
}

/// `GLF-Apps/default.nix` final = celui calculé depuis le registre, et
/// `customConfig/default.nix` final importe `./GLF-Apps` (§4.6).
fn check_wiring_result(ctx: &Context, entries: &BTreeMap<NixosPath, Entry>) -> Result<(), Outcome> {
    let paths = &ctx.ports.paths;
    let final_content = |rel: &str| -> Result<Option<Vec<u8>>, Outcome> {
        let path = NixosPath::new(rel).map_err(|e| Outcome::internal(e.to_string()))?;
        match entries.get(&path) {
            Some(entry) => Ok(entry.current.clone()),
            None => read_bounded(ctx, &paths.nixos_file(&path), rel),
        }
    };
    let missing_read = std::cell::RefCell::new(None);
    let modules = index_modules(&ctx.descriptors, |p| match entries.get(p) {
        Some(entry) => entry.current.is_some(),
        None => match ctx.ports.fs.metadata(&paths.nixos_file(p)) {
            Ok(info) => info.is_some(),
            Err(e) => {
                *missing_read.borrow_mut() = Some(e.to_string());
                false
            }
        },
    });
    if let Some(e) = missing_read.into_inner() {
        return Err(invalid(e));
    }
    let index = ctx
        .editor
        .render_index(&modules)
        .map_err(|e| Outcome::internal(format!("cannot render {GLF_APPS_INDEX}: {e}")))?;
    if final_content(GLF_APPS_INDEX)?.as_deref() != Some(index.as_bytes()) {
        return Err(invalid(format!(
            "{GLF_APPS_INDEX} does not match the modules of the compiled panels"
        )));
    }
    let default = final_content(CUSTOM_CONFIG_DEFAULT)?;
    let default_path =
        NixosPath::new(CUSTOM_CONFIG_DEFAULT).map_err(|e| Outcome::internal(e.to_string()))?;
    let imported = ctx
        .editor
        .has_import(text(&default_path, &default)?, GLF_APPS_IMPORT)
        .map_err(|e| invalid(format!("{CUSTOM_CONFIG_DEFAULT}: {e}")))?;
    if !imported {
        return Err(invalid(format!(
            "{CUSTOM_CONFIG_DEFAULT} does not import {GLF_APPS_IMPORT}"
        )));
    }
    Ok(())
}

/// Revérifie les empreintes (après une attente de glf-update, §5.9).
pub fn recheck(ctx: &Context, prepared: &Prepared) -> Result<(), Outcome> {
    let mut stale = Vec::new();
    for c in &prepared.checked {
        let content = ctx
            .ports
            .fs
            .read(&c.real)
            .map_err(|e| invalid(format!("{}: {e}", c.path)))?;
        if !c.expected.matches(content.as_deref()) {
            stale.push(c.path.to_string());
        }
    }
    if stale.is_empty() {
        Ok(())
    } else {
        Err(Outcome::refused(
            HelperExit::Conflict,
            reason::STALE_FILE,
            format!(
                "files changed during the wait for glf-update: {}",
                stale.join(", ")
            ),
        ))
    }
}
