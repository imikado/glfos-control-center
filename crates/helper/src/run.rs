//! Séquence complète du helper (spec §5.1, étapes 6 à 14 ; §5.6 ; §5.8).
//!
//! ```text
//! glfos-control-center-helper apply [--dry-run]              plan + secrets sur stdin
//! glfos-control-center-helper immediate [--dry-run]          actions immédiates (§5.6)
//! glfos-control-center-helper recover <restore|finish> [--dry-run]
//!                                                            reprise d'une application interrompue (§5.8)
//! glfos-control-center-helper --version
//! ```

use std::time::UNIX_EPOCH;

use glfos_core::entity::{decode_helper_input, HelperCommand, HelperExit, ProtocolError};
use glfos_panel_api::{EventSink, Phase, RebuildMode, ResultStatus, SecretStore, WaitReason};
use serde::Serialize;

use crate::context::Context;
use crate::host::LockGuard;
use crate::outcome::{reason, warning, Outcome, Reporter, WarningRecord};
use crate::rebuild::{
    choose_path, final_content, glf_update_args, lock_glf_update, pre_evaluate, run_glf_update,
    run_nixos_rebuild, staged_files, wait_for_glf_update, RebuildPath, RebuildResult,
};
use crate::revalidate::{recheck, revalidate, FileChange, Prepared};
use crate::root::ActionRoot;
use crate::transaction::{self, Journal, JournalState};

/// Choix de l'utilisateur pour une application interrompue (§5.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoverMode {
    /// Restaurer les sauvegardes du helper.
    Restore,
    /// Terminer : relancer la reconstruction avec les fichiers écrits.
    Finish,
}

/// Sous-commande.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// `apply` ou `immediate` : requête sur l'entrée standard.
    Request(HelperCommand),
    /// `recover <restore|finish>` : entrée standard ignorée.
    Recover(RecoverMode),
}

/// Ligne de commande analysée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cli {
    /// Sous-commande.
    pub command: Command,
    /// `--dry-run` : tout sauf écrire et reconstruire (§5.2).
    pub dry_run: bool,
}

/// Résultat de l'analyse de la ligne de commande.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parsed {
    /// `--version`.
    Version,
    /// Exécution.
    Run(Cli),
}

/// Analyse les arguments (sans le nom du programme). `None` : usage invalide.
pub fn parse_args(args: &[String]) -> Option<Parsed> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (rest, dry_run) = match args.split_last() {
        Some((&"--dry-run", rest)) => (rest, true),
        _ => (args.as_slice(), false),
    };
    let command = match rest {
        ["--version"] if !dry_run => return Some(Parsed::Version),
        ["apply"] => Command::Request(HelperCommand::Apply),
        ["immediate"] => Command::Request(HelperCommand::Immediate),
        ["recover", "restore"] => Command::Recover(RecoverMode::Restore),
        ["recover", "finish"] => Command::Recover(RecoverMode::Finish),
        _ => return None,
    };
    Some(Parsed::Run(Cli { command, dry_run }))
}

/// Taille maximale lue sur l'entrée standard : ligne du plan, puis les
/// secrets (valeur échappée en JSON, au pire 6 octets par octet).
pub fn max_input_bytes(ctx: &Context) -> usize {
    let l = &ctx.settings.limits;
    l.max_plan_bytes + 1 + l.max_secrets * (l.max_secret_bytes * 6 + 128)
}

/// `last-apply.json` (§5.8) : lu par l'interface au lancement suivant. Aucun
/// secret, aucun contenu de fichier.
#[derive(Debug, Serialize)]
struct LastApply<'a> {
    version: u32,
    command: &'a str,
    finished: u64,
    status: ResultStatus,
    reboot_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'a str>,
    exit_code: i32,
    panels: &'a [String],
    warnings: &'a [WarningRecord],
}

fn command_name(command: Command) -> &'static str {
    match command {
        Command::Request(c) => c.as_str(),
        Command::Recover(RecoverMode::Restore) => "recover restore",
        Command::Recover(RecoverMode::Finish) => "recover finish",
    }
}

fn write_last_apply(
    ctx: &Context,
    command: Command,
    outcome: &Outcome,
    panels: &[String],
    warnings: &[WarningRecord],
) -> Result<(), String> {
    transaction::ensure_state_dirs(ctx)?;
    let record = LastApply {
        version: 1,
        command: command_name(command),
        finished: ctx
            .ports
            .clock
            .now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        status: outcome.status,
        reboot_required: outcome.reboot_required,
        reason: outcome.reason,
        message: outcome.message.as_deref(),
        exit_code: outcome.exit.code(),
        panels,
        warnings,
    };
    let bytes = serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?;
    ctx.ports
        .fs
        .write_atomic(&ctx.ports.paths.last_apply(), &bytes, 0o644)
        .map_err(|e| e.to_string())
}

/// Verrou exclusif du helper (§5.8) : `None` si une autre application tourne.
fn lock_helper(ctx: &Context) -> Result<Option<LockGuard>, Outcome> {
    ctx.ports
        .fs
        .create_dir_all(&ctx.ports.paths.run_dir, 0o755)
        .map_err(|e| Outcome::internal(e.to_string()))?;
    ctx.host
        .try_lock(&ctx.ports.paths.helper_lock())
        .map_err(|e| Outcome::internal(format!("helper lock: {e}")))
}

fn protocol_outcome(e: ProtocolError) -> Outcome {
    match e {
        ProtocolError::VersionMismatch { .. } => Outcome::refused(
            HelperExit::ProtocolMismatch,
            reason::PROTOCOL_MISMATCH,
            format!("{e}: the interface and the helper come from different installations"),
        ),
        other => Outcome::refused(HelperExit::Refused, reason::INVALID_PLAN, other.to_string()),
    }
}

/// Exécute une sous-commande et renvoie le code de sortie. Le dernier
/// événement émis est toujours `result`.
pub fn execute(ctx: &Context, cli: Cli, input: &[u8], sink: &mut dyn EventSink) -> HelperExit {
    let mut rep = Reporter::new(sink, ctx.host.as_ref());
    if cli.dry_run {
        rep.warning(
            warning::DRY_RUN,
            "dry run: nothing is written nor rebuilt",
            None,
        );
    }
    let mut panels = Vec::new();
    let mut record = !cli.dry_run;
    let outcome = (|| {
        let _guard = if cli.dry_run {
            LockGuard::none()
        } else {
            match lock_helper(ctx)? {
                Some(guard) => guard,
                None => {
                    // Le résultat d'une autre application en cours ne doit pas
                    // être écrasé.
                    record = false;
                    return Err(Outcome::refused(
                        HelperExit::Busy,
                        reason::BUSY,
                        "another application is already running",
                    ));
                }
            }
        };
        match cli.command {
            Command::Request(command) => {
                if input.len() > max_input_bytes(ctx) {
                    return Err(Outcome::refused(
                        HelperExit::Refused,
                        reason::INVALID_PLAN,
                        "input too large",
                    ));
                }
                let (request, secrets) =
                    decode_helper_input(input, &ctx.settings.limits).map_err(protocol_outcome)?;
                panels = request
                    .plan
                    .panels
                    .iter()
                    .map(|p| p.panel.clone())
                    .collect();
                if command == HelperCommand::Apply {
                    check_no_pending_journal(ctx, cli.dry_run, &mut rep)?;
                }
                run_request(ctx, command, &request, &secrets, cli.dry_run, &mut rep)
            }
            Command::Recover(mode) => recover(ctx, mode, cli.dry_run, &mut rep),
        }
    })()
    .unwrap_or_else(|o| o);
    rep.emit(outcome.event());
    if record {
        if let Err(e) = write_last_apply(ctx, cli.command, &outcome, &panels, &rep.warnings) {
            ctx.host
                .journal(3, &format!("cannot write last-apply.json: {e}"));
        }
    }
    outcome.exit
}

fn check_no_pending_journal(
    ctx: &Context,
    dry_run: bool,
    log: &mut dyn EventSink,
) -> Result<(), Outcome> {
    match transaction::read_journal(ctx) {
        Ok(None) => Ok(()),
        Ok(Some(journal)) if dry_run => {
            log.log(&format!(
                "dry run: the application {} was interrupted; a real run would be refused",
                journal.id
            ));
            Ok(())
        }
        Ok(Some(journal)) => Err(Outcome::refused(
            HelperExit::RecoveryNeeded,
            reason::RECOVERY_NEEDED,
            format!(
                "the application {} was interrupted: finish it or restore the backups first",
                journal.id
            ),
        )),
        Err(e) => Err(Outcome::refused(
            HelperExit::RecoveryNeeded,
            reason::RECOVERY_NEEDED,
            format!("unreadable journal: {e}"),
        )),
    }
}

fn run_actions(
    ctx: &Context,
    prepared: &Prepared,
    phase: Phase,
    dry_run: bool,
    log: &mut dyn EventSink,
) -> Vec<(String, String)> {
    let root = ActionRoot::new(ctx, dry_run);
    let mut failures = Vec::new();
    for parsed in prepared.actions_of(phase) {
        let result = parsed.action.run(&root, log);
        root.flush(log);
        if let Err(e) = result {
            failures.push((
                parsed.panel.clone(),
                format!("{}: {e}", parsed.action.describe()),
            ));
        }
    }
    failures
}

fn run_request(
    ctx: &Context,
    command: HelperCommand,
    request: &glfos_core::entity::ApplyRequest,
    secrets: &SecretStore,
    dry_run: bool,
    rep: &mut Reporter<'_>,
) -> Result<Outcome, Outcome> {
    rep.step("validate", "Checking the changes");
    let prepared = revalidate(ctx, command, request, secrets, rep)?;
    match command {
        HelperCommand::Immediate => {
            rep.step("actions", "Running the actions");
            let failures = run_actions(ctx, &prepared, Phase::Immediate, dry_run, rep);
            match failures.first() {
                None => Ok(Outcome::success(false)),
                Some((panel, message)) => {
                    rep.warning(warning::ACTION_FAILED, message, Some(panel));
                    Ok(Outcome::failure(
                        HelperExit::Failed,
                        reason::ACTION_FAILED,
                        message.clone(),
                    ))
                }
            }
        }
        HelperCommand::Apply => apply(ctx, prepared, dry_run, rep),
    }
}

/// Étapes 8 à 14 d'une application différée.
fn apply(
    ctx: &Context,
    prepared: Prepared,
    dry_run: bool,
    rep: &mut Reporter<'_>,
) -> Result<Outcome, Outcome> {
    let rebuild = prepared.rebuild != RebuildMode::None && !prepared.changes.is_empty();
    if prepared.rebuild != RebuildMode::None && prepared.changes.is_empty() {
        rep.log("no file changes: nothing to rebuild");
    }
    if rebuild {
        let path = choose_path(ctx, &prepared, dry_run).map_err(Outcome::internal)?;
        if let RebuildPath::Fallback(why) = &path {
            if !ctx.host.is_executable(&ctx.settings.nixos_rebuild) {
                return Err(Outcome::refused(
                    HelperExit::Refused,
                    reason::INTERNAL_ERROR,
                    format!("{why}, and nixos-rebuild is missing: cannot rebuild"),
                ));
            }
            rep.warning(
                warning::FALLBACK_REBUILD,
                &format!("{why}: rebuilding with nixos-rebuild"),
                None,
            );
        }
        let fallback = matches!(path, RebuildPath::Fallback(_));

        rep.step("pre_evaluate", "Evaluating the new configuration");
        pre_evaluate(ctx, &prepared, dry_run, rep)?;

        rep.step("wait_update", "Checking for a running GLF OS update");
        let _glf_lock = if fallback && !dry_run {
            Some(lock_glf_update(ctx, rep)?)
        } else {
            wait_for_glf_update(ctx, WaitReason::GlfUpdateRunning, dry_run, rep)?;
            None
        };
        recheck(ctx, &prepared)?;

        rep.step("write", "Writing the configuration files");
        let scope: Vec<&FileChange> = prepared
            .changes
            .iter()
            .filter(|c| fallback || !c.is_staged())
            .collect();
        if dry_run {
            transaction::describe(ctx, &scope, rep);
            for failure in run_actions(ctx, &prepared, Phase::BeforeRebuild, true, rep) {
                rep.log(&format!("dry run: {}", failure.1));
            }
            let staged = staged_files(ctx, &prepared).map_err(Outcome::internal);
            if fallback {
                rep.log(&format!(
                    "dry run: would run {} {} --flake {}#…",
                    ctx.settings.nixos_rebuild.display(),
                    if prepared.rebuild == RebuildMode::Boot {
                        "boot"
                    } else {
                        "switch"
                    },
                    ctx.ports.paths.etc_nixos.display()
                ));
            } else {
                for (name, content) in staged? {
                    rep.log(&format!(
                        "dry run: would stage {name} ({} bytes)",
                        content.len()
                    ));
                }
                let args = glf_update_args(
                    &ctx.ports.paths.staging_root.join("apply-…"),
                    prepared.rebuild,
                );
                rep.log(&format!(
                    "dry run: would run {} {}",
                    ctx.ports.paths.glf_update.display(),
                    args.iter()
                        .map(|a| a.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
            }
        } else {
            let tx = transaction::begin(
                ctx,
                &scope,
                prepared.rebuild,
                fallback,
                &prepared.panels,
                rep,
            )
            .map_err(|e| {
                Outcome::failure(
                    HelperExit::Failed,
                    reason::REBUILD_FAILED,
                    format!("cannot write the configuration: {e}"),
                )
            })?;
            if let Some((panel, message)) =
                run_actions(ctx, &prepared, Phase::BeforeRebuild, false, rep).first()
            {
                return Err(restore_after(
                    ctx,
                    &tx.journal,
                    rep,
                    Outcome::failure(
                        HelperExit::Failed,
                        reason::ACTION_FAILED,
                        format!("panel {panel}: {message}"),
                    ),
                ));
            }
            let result = if fallback {
                let flake = final_content(ctx, &prepared, glfos_core::usecase::FLAKE_NIX)
                    .map_err(Outcome::internal)?
                    .unwrap_or_default();
                let configuration = ctx
                    .editor
                    .flake_configuration(&String::from_utf8_lossy(&flake));
                run_nixos_rebuild(ctx, &configuration, prepared.rebuild, rep)
            } else {
                match staged_files(ctx, &prepared) {
                    Ok(files) => run_glf_update(ctx, &files, prepared.rebuild, rep),
                    Err(e) => RebuildResult::Failed(Outcome::internal(e)),
                }
            };
            match result {
                RebuildResult::Success => {
                    if let Err(e) = transaction::commit(ctx, &tx.journal, rep) {
                        rep.log(&format!("cannot remove the journal: {e}"));
                    }
                }
                RebuildResult::Failed(outcome) => {
                    return Err(restore_after(ctx, &tx.journal, rep, outcome))
                }
                RebuildResult::KeepFiles(outcome) => return Err(outcome),
            }
        }
    }
    if !rebuild {
        // Pas de reconstruction : les actions « avant » sont lancées telles quelles.
        if let Some((panel, message)) =
            run_actions(ctx, &prepared, Phase::BeforeRebuild, dry_run, rep).first()
        {
            return Err(Outcome::failure(
                HelperExit::Failed,
                reason::ACTION_FAILED,
                format!("panel {panel}: {message}"),
            ));
        }
    }

    // Étape 14 : actions après reconstruction ; un échec est un avertissement
    // ciblé, la configuration n'est pas annulée (§5.8).
    if prepared.actions_of(Phase::AfterRebuild).next().is_some() {
        rep.step("actions", "Running the panel actions");
        for (panel, message) in run_actions(ctx, &prepared, Phase::AfterRebuild, dry_run, rep) {
            rep.warning(warning::ACTION_FAILED, &message, Some(&panel));
        }
    }
    Ok(Outcome::success(
        rebuild && prepared.rebuild == RebuildMode::Boot,
    ))
}

/// Restaure les fichiers du helper après un échec et rend l'issue.
fn restore_after(
    ctx: &Context,
    journal: &Journal,
    rep: &mut Reporter<'_>,
    outcome: Outcome,
) -> Outcome {
    rep.step("restore", "Restoring the previous files");
    match transaction::restore(ctx, journal, rep) {
        Ok(()) => outcome,
        Err(e) => Outcome::failure(
            HelperExit::RecoveryNeeded,
            reason::RECOVERY_NEEDED,
            format!(
                "{} ; the files of the Control Center could not be restored: {e}",
                outcome.message.unwrap_or_default()
            ),
        ),
    }
}

/// `recover restore|finish` : reprise d'une application interrompue (§5.8).
fn recover(
    ctx: &Context,
    mode: RecoverMode,
    dry_run: bool,
    rep: &mut Reporter<'_>,
) -> Result<Outcome, Outcome> {
    let journal = transaction::read_journal(ctx).map_err(Outcome::internal)?;
    let Some(journal) = journal else {
        rep.log("no interrupted application");
        return Ok(Outcome::success(false));
    };
    let current = ctx.host.canonical(&ctx.ports.paths.current_system);
    rep.log(&format!(
        "interrupted application {} ({:?}); active generation {}",
        journal.id,
        journal.state,
        if current.is_some() && current == journal.system_before {
            "unchanged"
        } else {
            "changed or unknown"
        }
    ));
    if dry_run {
        for f in &journal.files {
            rep.log(&format!(
                "dry run: would {} {}",
                match mode {
                    RecoverMode::Restore if f.existed => "restore",
                    RecoverMode::Restore => "delete",
                    RecoverMode::Finish => "keep",
                },
                f.path
            ));
        }
        return Ok(Outcome::success(false));
    }
    match mode {
        RecoverMode::Restore => {
            rep.step("restore", "Restoring the previous files");
            transaction::restore(ctx, &journal, rep).map_err(Outcome::internal)?;
            Ok(Outcome::success(false))
        }
        RecoverMode::Finish => {
            if journal.state != JournalState::Written {
                return Err(Outcome::refused(
                    HelperExit::Refused,
                    reason::RECOVERY_NEEDED,
                    "the files were not completely written: restore the backups instead",
                ));
            }
            rep.step("wait_update", "Checking for a running GLF OS update");
            let empty = Prepared {
                changes: vec![],
                checked: vec![],
                actions: vec![],
                rebuild: journal.rebuild,
                panels: journal.panels.clone(),
            };
            let result = if journal.fallback {
                let _lock = lock_glf_update(ctx, rep)?;
                let flake = final_content(ctx, &empty, glfos_core::usecase::FLAKE_NIX)
                    .map_err(Outcome::internal)?
                    .unwrap_or_default();
                let configuration = ctx
                    .editor
                    .flake_configuration(&String::from_utf8_lossy(&flake));
                run_nixos_rebuild(ctx, &configuration, journal.rebuild, rep)
            } else {
                wait_for_glf_update(ctx, WaitReason::GlfUpdateRunning, false, rep)?;
                match staged_files(ctx, &empty) {
                    Ok(files) => run_glf_update(ctx, &files, journal.rebuild, rep),
                    Err(e) => RebuildResult::Failed(Outcome::internal(e)),
                }
            };
            match result {
                RebuildResult::Success => {
                    transaction::commit(ctx, &journal, rep).map_err(Outcome::internal)?;
                    Ok(Outcome::success(journal.rebuild == RebuildMode::Boot))
                }
                RebuildResult::Failed(outcome) => Err(restore_after(ctx, &journal, rep, outcome)),
                RebuildResult::KeepFiles(outcome) => Err(outcome),
            }
        }
    }
}
