//! Étapes 8, 9, 11 à 13 de §5.1 : pré-évaluation, attente de glf-update,
//! dossier préparé, appel de glf-update (ou repli `nixos-rebuild`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use glfos_core::contract::FileKind;
use glfos_core::entity::HelperExit;
use glfos_core::usecase::{CUSTOMIZED_NIX, CUSTOMIZER_STATE, FLAKE_NIX, STAGED_FILES};
use glfos_panel_api::{Event, EventSink, LogStream, RebuildMode, WaitReason};

use crate::context::{Context, PreEvaluation};
use crate::host::LockGuard;
use crate::outcome::{reason, Outcome};
use crate::revalidate::Prepared;

/// Chemin de reconstruction (§5.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebuildPath {
    /// `glf-update --apply-config --staged <dir> [--switch]`.
    GlfUpdate,
    /// `nixos-rebuild <switch|boot> --flake /etc/nixos#<nom>` sous le verrou
    /// de glf-update ; la raison est signalée à l'interface.
    Fallback(String),
}

/// Contenu final d'un fichier de `/etc/nixos` : celui du plan s'il change,
/// sinon celui du disque.
pub fn final_content(
    ctx: &Context,
    prepared: &Prepared,
    rel: &str,
) -> Result<Option<Vec<u8>>, String> {
    if let Some(change) = prepared.change(rel) {
        return Ok(change.after.clone());
    }
    ctx.ports
        .fs
        .read(&ctx.ports.paths.etc_nixos.join(rel))
        .map_err(|e| e.to_string())
}

/// Choisit glf-update ou le repli (§5.5) : glf-update absent, sans
/// `apply-config=1`, ou fichiers de glf-customizer absents.
pub fn choose_path(
    ctx: &Context,
    prepared: &Prepared,
    dry_run: bool,
) -> Result<RebuildPath, String> {
    let glf_update = &ctx.ports.paths.glf_update;
    if !ctx.host.is_executable(glf_update) {
        return Ok(RebuildPath::Fallback(format!(
            "glf-update is missing ({})",
            glf_update.display()
        )));
    }
    for file in [CUSTOMIZED_NIX, CUSTOMIZER_STATE] {
        if final_content(ctx, prepared, file)?.is_none() {
            return Ok(RebuildPath::Fallback(format!("{file} is missing")));
        }
    }
    if dry_run {
        return Ok(RebuildPath::GlfUpdate);
    }
    let out = ctx
        .host
        .run_capture(
            glf_update,
            &["--capabilities".into()],
            None,
            ctx.settings.capabilities_timeout,
        )
        .map_err(|e| e.to_string())?;
    let supported = out.success()
        && String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|l| l.trim() == "apply-config=1");
    Ok(if supported {
        RebuildPath::GlfUpdate
    } else {
        RebuildPath::Fallback("glf-update does not support --apply-config".into())
    })
}

/// Étape 8 : `drvPath` de la configuration évalué sur une copie de
/// `/etc/nixos` contenant les fichiers produits (§5.8).
pub fn pre_evaluate(
    ctx: &Context,
    prepared: &Prepared,
    dry_run: bool,
    log: &mut dyn EventSink,
) -> Result<(), Outcome> {
    let failed =
        |m: String| Outcome::refused(HelperExit::Refused, reason::PRE_EVALUATION_FAILED, m);
    if ctx.settings.pre_evaluation == PreEvaluation::Skip {
        log.log("pre-evaluation skipped (test build)");
        return Ok(());
    }
    let flake = final_content(ctx, prepared, FLAKE_NIX)
        .map_err(failed)?
        .ok_or_else(|| failed("flake.nix is missing".into()))?;
    let configuration = ctx
        .editor
        .flake_configuration(&String::from_utf8_lossy(&flake));
    // Dossier de travail créé de façon sûre (BUG-INTEG-00-002) : nom aléatoire,
    // création exclusive en 0700, sous un dossier de root, propriétaire vérifié.
    let work = match private_workdir(ctx, "preeval-") {
        Ok(work) => work,
        Err(e) if dry_run => {
            log.log(&format!("dry run: pre-evaluation skipped ({e})"));
            return Ok(());
        }
        Err(e) => return Err(Outcome::internal(e)),
    };
    let dir = work.path().join("etc-nixos");
    let result = (|| {
        glfos_system::fs::copy_tree(&ctx.ports.paths.etc_nixos, &dir, &|_| false)
            .map_err(|e| Outcome::internal(format!("copy of /etc/nixos: {e}")))?;
        for change in &prepared.changes {
            let target = dir.join(change.path.as_str());
            let io = |e: std::io::Error| Outcome::internal(format!("{}: {e}", target.display()));
            match &change.after {
                Some(content) => {
                    if let Some(parent) = target.parent() {
                        // La copie garde les droits de l'original (`GLF-Apps/` en 0555).
                        make_writable(&dir, parent);
                        std::fs::create_dir_all(parent).map_err(io)?;
                    }
                    // La copie peut être en lecture seule (`GLF-Apps/` en 0444).
                    let _ = std::fs::remove_file(&target);
                    std::fs::write(&target, content).map_err(io)?;
                }
                None => {
                    let _ = std::fs::remove_file(&target);
                }
            }
        }
        log.log(&format!(
            "evaluating nixosConfigurations.\"{configuration}\" on a copy of /etc/nixos"
        ));
        // Cache de nix isolé : l'état de `/root/.cache/nix` (SQLite abîmé par une
        // coupure) n'influence ni la sécurité ni la fiabilité (BUG-TEST-20-003).
        let isolated;
        let nix: &dyn glfos_core::contract::NixEvaluator = match &ctx.settings.nix_tools {
            Some(tools) => {
                use std::os::unix::fs::DirBuilderExt;
                let cache = work.path().join("xdg-cache");
                std::fs::DirBuilder::new()
                    .mode(0o700)
                    .create(&cache)
                    .map_err(|e| Outcome::internal(format!("{}: {e}", cache.display())))?;
                isolated = glfos_system::nix_eval::NixCli::with_tools(tools.clone())
                    .env("XDG_CACHE_HOME", &cache);
                &isolated
            }
            None => &*ctx.ports.nix,
        };
        nix.toplevel_drv_path(&dir, &configuration)
            .map(|drv| log.log(&format!("evaluation succeeded: {drv}")))
            .map_err(|e| failed(e.to_string()))
    })();
    // Le dossier de travail est supprimé à la chute de `work` (après avoir
    // rouvert les dossiers copiés en lecture seule).
    make_tree_writable(work.path());
    drop(work);
    result
}

/// Ajoute `u+rwx` aux dossiers de `root` à `leaf` (ancêtres de `leaf` inclus,
/// liens non suivis) : la copie garde les droits de l'original.
fn make_writable(root: &Path, leaf: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(relative) = leaf.strip_prefix(root) else {
        return;
    };
    let mut current = root.to_owned();
    let chmod = |path: &Path| {
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if meta.is_dir() {
                let _ = std::fs::set_permissions(
                    path,
                    std::fs::Permissions::from_mode(meta.permissions().mode() | 0o700),
                );
            }
        }
    };
    chmod(&current);
    for part in relative.components() {
        current.push(part);
        chmod(&current);
    }
}

/// Rend tout dossier de l'arborescence accessible en écriture (liens non suivis).
fn make_tree_writable(dir: &Path) {
    make_writable(dir, dir);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            make_tree_writable(&entry.path());
        }
    }
}

/// Crée un dossier de travail **privé** pour le helper root : nom aléatoire,
/// création exclusive en `0700` (jamais un chemin prévisible, jamais `/tmp` ni
/// `TMPDIR`), sous `run_dir` (`/run/glfos-control-center`). Le dossier parent
/// et le dossier créé doivent appartenir à l'utilisateur du helper, ne pas être
/// des liens symboliques, et ne pas être accessibles aux autres.
pub fn private_workdir(ctx: &Context, prefix: &str) -> Result<tempfile::TempDir, String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let uid = ctx.host.uid();
    let parent = &ctx.ports.paths.run_dir;
    ctx.ports
        .fs
        .create_dir_all(parent, 0o755)
        .map_err(|e| format!("{}: {e}", parent.display()))?;
    let check = |path: &Path, forbidden_mode: u32| -> Result<(), String> {
        let meta =
            std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & forbidden_mode != 0 {
            return Err(format!(
                "{}: not a private directory owned by the helper user",
                path.display()
            ));
        }
        Ok(())
    };
    // Parent : pas d'écriture pour le groupe ni les autres.
    check(parent, 0o022)?;
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .rand_bytes(16)
        // Droits explicites (sinon 0777 moins l'umask).
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)
        .map_err(|e| format!("{}: {e}", parent.display()))?;
    check(dir.path(), 0o077)?;
    Ok(dir)
}

fn unix_secs(t: std::time::SystemTime) -> Option<u64> {
    t.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

/// Étape 9 (et attente après un code `75`) : attend qu'aucun glf-update ne
/// tienne son verrou, sans jamais le prendre (§5.9). Renvoie `true` s'il a
/// fallu attendre.
pub fn wait_for_glf_update(
    ctx: &Context,
    reason_: WaitReason,
    dry_run: bool,
    log: &mut dyn EventSink,
) -> Result<bool, Outcome> {
    let start = ctx.ports.clock.now();
    let mut waited = false;
    loop {
        match ctx.ports.updates.lock_held() {
            Ok(false) => return Ok(waited),
            Ok(true) => {}
            Err(e) => {
                // glf-update protège lui-même son verrou (code 75, traité plus loin).
                log.log(&format!("cannot check whether glf-update is running: {e}"));
                return Ok(waited);
            }
        }
        if dry_run {
            log.log("dry run: a glf-update is running; the helper would wait for its end");
            return Ok(false);
        }
        if !waited {
            let status = ctx.ports.updates.status().ok();
            let running = status.and_then(|s| s.running);
            ctx.host.journal(5, "waiting for the running glf-update");
            log.emit(Event::Waiting {
                reason: reason_,
                since: running.as_ref().and_then(|r| r.since).and_then(unix_secs),
                detail: running.and_then(|r| r.progress.last().cloned()),
            });
            waited = true;
        }
        let elapsed = ctx
            .ports
            .clock
            .now()
            .duration_since(start)
            .unwrap_or(Duration::ZERO);
        if elapsed >= ctx.settings.wait_limit {
            return Err(Outcome::refused(
                HelperExit::WaitTimeout,
                reason::WAIT_TIMEOUT,
                "glf-update is still running after the waiting limit",
            ));
        }
        ctx.host.sleep(ctx.settings.poll_interval);
    }
}

/// Prend le verrou de glf-update pour le repli `nixos-rebuild` (§5.5), en
/// attendant sa libération (2 h au plus).
pub fn lock_glf_update(ctx: &Context, log: &mut dyn EventSink) -> Result<LockGuard, Outcome> {
    let path = &ctx.ports.paths.glf_update_lock;
    if let Some(parent) = path.parent() {
        ctx.ports
            .fs
            .create_dir_all(parent, 0o755)
            .map_err(|e| Outcome::internal(e.to_string()))?;
    }
    let start = ctx.ports.clock.now();
    let mut waited = false;
    loop {
        match ctx.host.try_lock(path) {
            Ok(Some(guard)) => return Ok(guard),
            Ok(None) => {}
            Err(e) => return Err(Outcome::internal(format!("glf-update lock: {e}"))),
        }
        if !waited {
            log.emit(Event::Waiting {
                reason: WaitReason::GlfUpdateRunning,
                since: None,
                detail: None,
            });
            waited = true;
        }
        let elapsed = ctx
            .ports
            .clock
            .now()
            .duration_since(start)
            .unwrap_or(Duration::ZERO);
        if elapsed >= ctx.settings.wait_limit {
            return Err(Outcome::refused(
                HelperExit::WaitTimeout,
                reason::WAIT_TIMEOUT,
                "glf-update is still running after the waiting limit",
            ));
        }
        ctx.host.sleep(ctx.settings.poll_interval);
    }
}

/// Contenu du dossier préparé : `customized.nix` et `glf-customizer-state.nix`
/// (modifiés, ou copiés à l'identique), `flake.nix` s'il change (§5.1).
pub fn staged_files(
    ctx: &Context,
    prepared: &Prepared,
) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let mut out = Vec::new();
    for name in STAGED_FILES {
        let content = match prepared.change(name) {
            Some(change) => Some(
                change
                    .after
                    .clone()
                    .ok_or_else(|| format!("{name} cannot be deleted"))?,
            ),
            None if name == FLAKE_NIX => None,
            None => Some(
                final_content(ctx, prepared, name)?.ok_or_else(|| format!("{name} is missing"))?,
            ),
        };
        if let Some(content) = content {
            out.push((name, content));
        }
    }
    Ok(out)
}

/// Étape 11 : `/run/glf-customizer/apply-*`, root, `0700`, enfant direct de
/// la racine, sans lien (conditions de glf-update 1.5.0, §5.5).
pub fn stage(ctx: &Context, files: &[(&'static str, Vec<u8>)]) -> Result<PathBuf, String> {
    let root = &ctx.ports.paths.staging_root;
    let fs = &ctx.ports.fs;
    if fs.metadata(root).map_err(|e| e.to_string())?.is_none() {
        if let Some(parent) = root.parent() {
            fs.create_dir_all(parent, 0o755)
                .map_err(|e| e.to_string())?;
        }
        ctx.host
            .create_private_dir(root)
            .map_err(|e| e.to_string())?;
    }
    let info = fs
        .metadata(root)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{} is missing", root.display()))?;
    if info.kind != FileKind::Dir || info.uid != ctx.host.uid() || info.mode & 0o022 != 0 {
        return Err(format!("{}: unsafe staging root", root.display()));
    }
    let nanos = ctx
        .ports
        .clock
        .now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = root.join(format!("apply-{}-{nanos}", std::process::id()));
    ctx.host
        .create_private_dir(&dir)
        .map_err(|e| e.to_string())?;
    for (name, content) in files {
        if let Err(e) = fs.write_atomic(&dir.join(name), content, 0o600) {
            let _ = ctx.host.remove_tree(&dir);
            return Err(e.to_string());
        }
    }
    Ok(dir)
}

/// Arguments de glf-update (§5.1 : `--switch` seulement en mode `switch`).
pub fn glf_update_args(staging: &Path, mode: RebuildMode) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "--apply-config".into(),
        "--staged".into(),
        staging.as_os_str().to_owned(),
    ];
    if mode == RebuildMode::Switch {
        args.push("--switch".into());
    }
    args
}

/// Résultat de la reconstruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebuildResult {
    /// Code `0` : valider la transaction.
    Success,
    /// Échec : restaurer les fichiers du helper puis rendre cette issue.
    Failed(Outcome),
    /// Attente interrompue après un code `75` : fichiers gardés, journal
    /// conservé (reprise au lancement suivant, §5.9).
    KeepFiles(Outcome),
}

/// Relaie la sortie d'un programme en événements `log`.
fn relay(log: &mut dyn EventSink) -> impl FnMut(LogStream, &str) + '_ {
    move |stream, line| {
        log.emit(Event::Log {
            stream,
            line: line.to_owned(),
        })
    }
}

/// Étapes 11 à 13 avec glf-update, et traitement de ses codes (§5.5, §5.9).
pub fn run_glf_update(
    ctx: &Context,
    files: &[(&'static str, Vec<u8>)],
    mode: RebuildMode,
    log: &mut dyn EventSink,
) -> RebuildResult {
    let program = ctx.ports.paths.glf_update.clone();
    let mut attempts = 0;
    loop {
        log.step("stage", "Preparing the configuration for glf-update");
        let dir = match stage(ctx, files) {
            Ok(dir) => dir,
            Err(e) => {
                return RebuildResult::Failed(Outcome::failure(
                    HelperExit::Failed,
                    reason::REBUILD_FAILED,
                    format!("cannot prepare the staging directory: {e}"),
                ))
            }
        };
        log.step("rebuild", "Rebuilding the system");
        let args = glf_update_args(&dir, mode);
        log.log(&format!(
            "{} {}",
            program.display(),
            args.iter()
                .map(|a| a.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ")
        ));
        let code = ctx.host.run_streaming(&program, &args, &mut relay(log));
        // glf-update retire lui-même le dossier dans certains cas (code 76).
        let _ = ctx.host.remove_tree(&dir);
        let failed = |exit, reason_, message: String| {
            RebuildResult::Failed(Outcome::failure(exit, reason_, message))
        };
        match code {
            Ok(Some(0)) => return RebuildResult::Success,
            Ok(Some(1)) => {
                return failed(
                    HelperExit::Failed,
                    reason::REBUILD_FAILED,
                    "glf-update failed and restored its files".into(),
                )
            }
            Ok(Some(2)) => return failed(
                HelperExit::Failed,
                reason::STAGING_REFUSED,
                "glf-update refused the staging directory (internal error of the Control Center)"
                    .into(),
            ),
            Ok(Some(75)) => {
                attempts += 1;
                log.log("glf-update is already running: our files are kept, waiting for its end");
                if attempts > ctx.settings.max_retries {
                    return RebuildResult::KeepFiles(Outcome::failure(
                        HelperExit::WaitTimeout,
                        reason::WAIT_TIMEOUT,
                        "glf-update kept answering that an update is running",
                    ));
                }
                // Le verrou peut être relâché entre l'échec et ce contrôle :
                // l'événement est émis dans tous les cas.
                log.emit(Event::Waiting {
                    reason: WaitReason::GlfUpdateRetry,
                    since: None,
                    detail: None,
                });
                match wait_for_glf_update(ctx, WaitReason::GlfUpdateRetry, false, log) {
                    Ok(_) => continue,
                    Err(outcome) => return RebuildResult::KeepFiles(outcome),
                }
            }
            Ok(Some(76)) => {
                return failed(
                    HelperExit::RetryNeeded,
                    reason::RETRY_NEEDED,
                    "glf-update resumed an interrupted installation; apply again".into(),
                )
            }
            Ok(Some(other)) => {
                return failed(
                    HelperExit::Failed,
                    reason::REBUILD_FAILED,
                    format!("glf-update exited with code {other}"),
                )
            }
            Ok(None) => {
                return failed(
                    HelperExit::Failed,
                    reason::REBUILD_FAILED,
                    "glf-update was killed by a signal".into(),
                )
            }
            Err(e) => {
                return failed(
                    HelperExit::Failed,
                    reason::REBUILD_FAILED,
                    format!("cannot start glf-update: {e}"),
                )
            }
        }
    }
}

/// Repli : `nixos-rebuild <switch|boot> --flake /etc/nixos#<nom>`, lancé
/// sous le verrou de glf-update déjà tenu par l'appelant (§5.5).
pub fn run_nixos_rebuild(
    ctx: &Context,
    configuration: &str,
    mode: RebuildMode,
    log: &mut dyn EventSink,
) -> RebuildResult {
    log.step("rebuild", "Rebuilding the system");
    let program = &ctx.settings.nixos_rebuild;
    let action = if mode == RebuildMode::Boot {
        "boot"
    } else {
        "switch"
    };
    let target = format!("{}#{configuration}", ctx.ports.paths.etc_nixos.display());
    let args: Vec<OsString> = vec![action.into(), "--flake".into(), target.clone().into()];
    log.log(&format!("{} {action} --flake {target}", program.display()));
    match ctx.host.run_streaming(program, &args, &mut relay(log)) {
        Ok(Some(0)) => RebuildResult::Success,
        Ok(code) => RebuildResult::Failed(Outcome::failure(
            HelperExit::Failed,
            reason::REBUILD_FAILED,
            format!(
                "nixos-rebuild failed ({})",
                code.map_or("signal".into(), |c| format!("code {c}"))
            ),
        )),
        Err(e) => RebuildResult::Failed(Outcome::failure(
            HelperExit::Failed,
            reason::REBUILD_FAILED,
            format!("cannot start nixos-rebuild: {e}"),
        )),
    }
}
