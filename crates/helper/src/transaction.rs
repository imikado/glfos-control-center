//! Transaction du Control Center (spec §4.6 « Droits », §5.1 étape 10, §5.8).
//!
//! `customConfig/GLF-Apps/`, `customConfig/default.nix`,
//! `hardware-configuration.nix` et les anciens fichiers migrés sont hors de la
//! transaction de glf-update : le helper les sauvegarde et tient un journal.
//!
//! 1. sauvegarde des fichiers touchés dans
//!    `/var/lib/glfos-control-center/backups/<id>/` (`0700`, fichiers `0600`,
//!    `manifest.json`) ;
//! 2. journal `/var/lib/glfos-control-center/journal.json` (`0644`, aucun
//!    contenu de fichier, aucun secret) ;
//! 3. écritures atomiques : `GLF-Apps/` en `0444` (fichiers) et `0555`
//!    (dossiers), les autres fichiers gardent leurs droits ;
//! 4. validation ([`commit`]) au code `0` de glf-update : journal retiré,
//!    rotation des sauvegardes (10 dernières) ; sinon [`restore`].
//!
//! Le journal survit à une coupure : au lancement suivant, l'application
//! interrompue est détectée (code `8`) et l'utilisateur choisit de terminer
//! ou de restaurer (§5.8, [`crate::recovery`]).

use std::path::{Path, PathBuf};

use glfos_core::contract::{FileKind, PortError};
use glfos_panel_api::{EventSink, NixosPath, RebuildMode, GLF_APPS_DIR};
use serde::{Deserialize, Serialize};

use crate::context::Context;
use crate::revalidate::FileChange;

/// Droits des fichiers de `GLF-Apps/` (§4.6).
pub const GLF_APPS_FILE_MODE: u32 = 0o444;
/// Droits des dossiers de `GLF-Apps/` (§4.6).
pub const GLF_APPS_DIR_MODE: u32 = 0o555;
/// Droits d'un nouveau dossier hors de `GLF-Apps/`.
const OTHER_DIR_MODE: u32 = 0o755;
/// Droits d'un nouveau fichier hors de `GLF-Apps/`.
const OTHER_FILE_MODE: u32 = 0o644;
/// Version du format du journal.
pub const JOURNAL_VERSION: u32 = 1;

/// État de la transaction enregistré dans le journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalState {
    /// Écriture en cours : les fichiers sont peut-être à moitié écrits.
    Writing,
    /// Fichiers écrits, reconstruction lancée ou à lancer.
    Written,
}

/// Fichier de la transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalFile {
    /// Chemin relatif à `/etc/nixos`.
    pub path: NixosPath,
    /// Le fichier existait avant (copie dans le dossier de sauvegarde).
    pub existed: bool,
    /// Ses droits d'origine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
    /// Nom de la copie dans le dossier de sauvegarde.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
}

/// Droits d'origine d'un dossier rendu temporairement inscriptible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirMode {
    /// Dossier (chemin réel).
    pub path: PathBuf,
    /// Droits d'origine.
    pub mode: u32,
}

/// Journal du helper (`journal.json`). Ne contient que des chemins et des
/// métadonnées : jamais de contenu ni de secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    /// Version du format.
    pub version: u32,
    /// Identifiant de l'application (aussi nom du dossier de sauvegarde).
    pub id: String,
    /// État.
    pub state: JournalState,
    /// Début (secondes Unix).
    pub started: u64,
    /// Mode de reconstruction demandé.
    pub rebuild: RebuildMode,
    /// Repli `nixos-rebuild` (fichiers de glf-update compris dans la transaction).
    pub fallback: bool,
    /// Panneaux du plan.
    pub panels: Vec<String>,
    /// Génération active au début (`/run/current-system`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_before: Option<PathBuf>,
    /// Dossier de sauvegarde.
    pub backup_dir: PathBuf,
    /// Fichiers touchés.
    pub files: Vec<JournalFile>,
    /// Dossiers créés (à retirer en cas de restauration), du plus haut au plus profond.
    pub created_dirs: Vec<PathBuf>,
}

fn port(e: PortError) -> String {
    e.to_string()
}

/// Lit le journal ; `Ok(None)` s'il n'y en a pas.
pub fn read_journal(ctx: &Context) -> Result<Option<Journal>, String> {
    let path = ctx.ports.paths.journal();
    match ctx.ports.fs.read(&path).map_err(port)? {
        None => Ok(None),
        Some(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
    }
}

fn write_journal(ctx: &Context, journal: &Journal) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(journal).map_err(|e| e.to_string())?;
    ctx.ports
        .fs
        .write_atomic(&ctx.ports.paths.journal(), &bytes, 0o644)
        .map_err(port)
}

/// Prépare le dossier d'état (`0755` : l'interface lit `last-apply.json` et
/// `journal.json`) et le dossier des sauvegardes (`0700`).
pub fn ensure_state_dirs(ctx: &Context) -> Result<(), String> {
    let paths = &ctx.ports.paths;
    ctx.ports
        .fs
        .create_dir_all(&paths.state_dir, 0o755)
        .map_err(port)?;
    ctx.ports
        .fs
        .create_dir_all(&paths.backups_dir(), 0o700)
        .map_err(port)
}

/// Droits finaux d'un fichier écrit.
fn file_mode(change: &FileChange, original: Option<u32>) -> u32 {
    if change.in_glf_apps() {
        GLF_APPS_FILE_MODE
    } else {
        original.unwrap_or(OTHER_FILE_MODE)
    }
}

/// Rend inscriptibles les dossiers parents existants (`customConfig/` et
/// `GLF-Apps/` sont en `0555`) ; les droits d'origine sont rendus par
/// [`restore_dir_modes`]. Sans effet en root, nécessaire en bac à sable.
fn unlock_dirs(ctx: &Context, dirs: &[PathBuf]) -> Result<Vec<DirMode>, String> {
    let mut changed = Vec::new();
    for dir in dirs {
        if let Some(info) = ctx.ports.fs.metadata(dir).map_err(port)? {
            if info.kind != FileKind::Dir {
                return Err(format!("{}: not a directory", dir.display()));
            }
            if info.mode & 0o200 == 0 {
                ctx.host.set_mode(dir, info.mode | 0o200).map_err(port)?;
                changed.push(DirMode {
                    path: dir.clone(),
                    mode: info.mode,
                });
            }
        }
    }
    Ok(changed)
}

fn restore_dir_modes(ctx: &Context, modes: &[DirMode]) -> Result<(), String> {
    for m in modes.iter().rev() {
        ctx.host.set_mode(&m.path, m.mode).map_err(port)?;
    }
    Ok(())
}

/// Dossiers parents (réels) d'un fichier de `/etc/nixos`, de `/etc/nixos`
/// exclu jusqu'au parent direct.
fn parents(ctx: &Context, path: &NixosPath) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut current = ctx.ports.paths.etc_nixos.clone();
    let parts: Vec<&str> = path.components().collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        current = current.join(part);
        out.push(current.clone());
    }
    out
}

/// Dossier de `/etc/nixos` situé dans `GLF-Apps/` (lui compris).
fn dir_in_glf_apps(ctx: &Context, dir: &Path) -> bool {
    dir.starts_with(ctx.ports.paths.etc_nixos.join(GLF_APPS_DIR))
}

/// Transaction ouverte (fichiers écrits, journal présent).
#[derive(Debug)]
pub struct Transaction {
    /// Journal.
    pub journal: Journal,
}

/// Décrit la transaction sans rien écrire (`--dry-run`).
pub fn describe(ctx: &Context, changes: &[&FileChange], log: &mut dyn EventSink) {
    for change in changes {
        let original = ctx
            .ports
            .fs
            .metadata(&change.real)
            .ok()
            .flatten()
            .map(|i| i.mode);
        match &change.after {
            Some(after) => log.log(&format!(
                "dry run: would write {} ({} bytes, mode {:o}){}",
                change.path,
                after.len(),
                file_mode(change, original),
                if change.before.is_some() {
                    ", after a backup"
                } else {
                    ""
                }
            )),
            None => log.log(&format!(
                "dry run: would delete {}, after a backup",
                change.path
            )),
        }
    }
}

/// Ouvre la transaction : sauvegardes, journal, écritures. En cas d'erreur
/// pendant les écritures, les fichiers sont restaurés avant de rendre l'erreur.
pub fn begin(
    ctx: &Context,
    changes: &[&FileChange],
    rebuild: RebuildMode,
    fallback: bool,
    panels: &[String],
    log: &mut dyn EventSink,
) -> Result<Transaction, String> {
    let paths = &ctx.ports.paths;
    ensure_state_dirs(ctx)?;
    let since_epoch = ctx
        .ports
        .clock
        .now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let now = since_epoch.as_secs();
    // Ordre lexicographique = ordre chronologique (rotation).
    let id = format!(
        "{now:012}-{:09}-{}",
        since_epoch.subsec_nanos(),
        std::process::id()
    );
    let backup_dir = paths.backups_dir().join(&id);
    ctx.host.create_private_dir(&backup_dir).map_err(port)?;

    // 1. Sauvegardes.
    let mut files = Vec::new();
    for (n, change) in changes.iter().enumerate() {
        let mode = ctx
            .ports
            .fs
            .metadata(&change.real)
            .map_err(port)?
            .map(|i| i.mode);
        let backup = match &change.before {
            Some(content) => {
                let name = format!("{n:03}");
                ctx.ports
                    .fs
                    .write_atomic(&backup_dir.join(&name), content, 0o600)
                    .map_err(port)?;
                Some(name)
            }
            None => None,
        };
        files.push(JournalFile {
            path: change.path.clone(),
            existed: change.before.is_some(),
            mode,
            backup,
        });
    }

    // Dossiers à créer, du plus haut au plus profond.
    let mut created_dirs = Vec::new();
    for change in changes.iter().filter(|c| c.after.is_some()) {
        for dir in parents(ctx, &change.path) {
            if !created_dirs.contains(&dir) && ctx.ports.fs.metadata(&dir).map_err(port)?.is_none()
            {
                created_dirs.push(dir);
            }
        }
    }

    let mut journal = Journal {
        version: JOURNAL_VERSION,
        id,
        state: JournalState::Writing,
        started: now,
        rebuild,
        fallback,
        panels: panels.to_vec(),
        system_before: ctx.host.canonical(&paths.current_system),
        backup_dir: backup_dir.clone(),
        files,
        created_dirs,
    };
    let manifest = serde_json::to_vec_pretty(&journal).map_err(|e| e.to_string())?;
    ctx.ports
        .fs
        .write_atomic(&backup_dir.join("manifest.json"), &manifest, 0o600)
        .map_err(port)?;
    write_journal(ctx, &journal)?;
    log.log(&format!(
        "backup of {} file(s) in {}",
        changes.len(),
        backup_dir.display()
    ));

    // 2. Écritures ; restauration immédiate en cas d'échec.
    if let Err(e) = write_changes(ctx, changes, &journal, log) {
        log.log(&format!("write failed: {e}; restoring"));
        if let Err(r) = restore(ctx, &journal, log) {
            log.log(&format!("restore failed: {r}"));
        }
        return Err(e);
    }
    journal.state = JournalState::Written;
    write_journal(ctx, &journal)?;
    Ok(Transaction { journal })
}

fn write_changes(
    ctx: &Context,
    changes: &[&FileChange],
    journal: &Journal,
    log: &mut dyn EventSink,
) -> Result<(), String> {
    let etc = &ctx.ports.paths.etc_nixos;
    // Parents existants à rendre inscriptibles (les dossiers créés le sont déjà).
    let mut existing: Vec<PathBuf> = vec![etc.clone()];
    for change in changes {
        for dir in parents(ctx, &change.path) {
            if !journal.created_dirs.contains(&dir) && !existing.contains(&dir) {
                existing.push(dir);
            }
        }
    }
    let modes = unlock_dirs(ctx, &existing)?;
    let result = (|| {
        for dir in &journal.created_dirs {
            ctx.ports
                .fs
                .create_dir_all(dir, OTHER_DIR_MODE)
                .map_err(port)?;
        }
        for (change, file) in changes.iter().zip(&journal.files) {
            match &change.after {
                Some(content) => {
                    let mode = file_mode(change, file.mode);
                    ctx.ports
                        .fs
                        .write_atomic(&change.real, content, mode)
                        .map_err(port)?;
                    log.log(&format!("written {} (mode {mode:o})", change.path));
                }
                None => {
                    ctx.ports.fs.remove_file(&change.real).map_err(port)?;
                    log.log(&format!("deleted {}", change.path));
                }
            }
        }
        Ok(())
    })();
    // Droits des dossiers, même après un échec.
    let restored = restore_dir_modes(ctx, &modes);
    let mut finalize = Ok(());
    for dir in &journal.created_dirs {
        let mode = if dir_in_glf_apps(ctx, dir) {
            GLF_APPS_DIR_MODE
        } else {
            OTHER_DIR_MODE
        };
        if let Err(e) = ctx.host.set_mode(dir, mode) {
            finalize = Err(port(e));
        }
    }
    // `GLF-Apps/` suit la convention de `customConfig/` même s'il existait (§4.6).
    if result.is_ok() {
        for dir in existing.iter().filter(|d| dir_in_glf_apps(ctx, d)) {
            if let Ok(Some(info)) = ctx.ports.fs.metadata(dir) {
                if info.mode != GLF_APPS_DIR_MODE {
                    if let Err(e) = ctx.host.set_mode(dir, GLF_APPS_DIR_MODE) {
                        finalize = Err(port(e));
                    }
                }
            }
        }
    }
    result.and(restored).and(finalize)
}

/// Restaure les fichiers d'une transaction depuis ses sauvegardes, puis
/// retire le journal. Utilisé après un échec, et par la reprise (§5.8).
pub fn restore(ctx: &Context, journal: &Journal, log: &mut dyn EventSink) -> Result<(), String> {
    let paths = &ctx.ports.paths;
    let mut dirs: Vec<PathBuf> = vec![paths.etc_nixos.clone()];
    for file in &journal.files {
        for dir in parents(ctx, &file.path) {
            if !dirs.contains(&dir) && ctx.ports.fs.metadata(&dir).map_err(port)?.is_some() {
                dirs.push(dir);
            }
        }
    }
    let modes = unlock_dirs(ctx, &dirs)?;
    let mut errors = Vec::new();
    for file in &journal.files {
        let real = paths.nixos_file(&file.path);
        let result = match (&file.backup, file.existed) {
            (Some(name), true) => ctx
                .ports
                .fs
                .read(&journal.backup_dir.join(name))
                .map_err(port)
                .and_then(|c| c.ok_or_else(|| format!("backup {name} is missing")))
                .and_then(|content| {
                    ctx.ports
                        .fs
                        .write_atomic(&real, &content, file.mode.unwrap_or(OTHER_FILE_MODE))
                        .map_err(port)
                }),
            (None, false) => ctx.ports.fs.remove_file(&real).map_err(port),
            _ => Err("inconsistent journal entry".to_owned()),
        };
        match result {
            Ok(()) => log.log(&format!("restored {}", file.path)),
            Err(e) => errors.push(format!("{}: {e}", file.path)),
        }
    }
    for dir in journal.created_dirs.iter().rev() {
        // Un dossier créé par la transaction et resté non vide n'est pas retiré.
        let _ = ctx.host.set_mode(dir, OTHER_DIR_MODE);
        if ctx.host.remove_dir(dir).is_err() {
            log.log(&format!("{} kept (not empty)", dir.display()));
        }
    }
    let kept: Vec<DirMode> = modes
        .into_iter()
        .filter(|m| !journal.created_dirs.contains(&m.path))
        .collect();
    if let Err(e) = restore_dir_modes(ctx, &kept) {
        errors.push(e);
    }
    if !errors.is_empty() {
        return Err(format!("restore incomplete: {}", errors.join("; ")));
    }
    ctx.ports.fs.remove_file(&paths.journal()).map_err(port)?;
    rotate(ctx, log);
    Ok(())
}

/// Valide la transaction : journal retiré, sauvegardes gardées pour la
/// rotation.
pub fn commit(ctx: &Context, journal: &Journal, log: &mut dyn EventSink) -> Result<(), String> {
    ctx.ports
        .fs
        .remove_file(&ctx.ports.paths.journal())
        .map_err(port)?;
    log.log(&format!("transaction {} committed", journal.id));
    rotate(ctx, log);
    Ok(())
}

/// Garde les `backups_kept` sauvegardes les plus récentes (§4.6).
pub fn rotate(ctx: &Context, log: &mut dyn EventSink) {
    let dir = ctx.ports.paths.backups_dir();
    let Ok(mut names) = ctx.ports.fs.list_dir(&dir) else {
        return;
    };
    names.sort();
    let excess = names.len().saturating_sub(ctx.settings.backups_kept);
    for name in names.into_iter().take(excess) {
        match ctx.host.remove_tree(&dir.join(&name)) {
            Ok(()) => log.log(&format!("old backup {name} removed")),
            Err(e) => log.log(&format!("old backup {name} not removed: {e}")),
        }
    }
}
