//! **Appliquer**, **Annuler**, **Voir** (spec §3.3, §5.1, §5.8, §5.9).
//!
//! Déroulé de **Appliquer**, sans jamais bloquer le thread GTK :
//! 1. `validate()` de chaque panneau modifié (une erreur renvoie au panneau) ;
//! 2. `contribution()` et migrations, fusion en plan ;
//! 3. vérifications hors du thread GTK : branchement, espace disque,
//!    glf-update en cours (attente avant le mot de passe), mise à jour
//!    automatique imminente, connexion ;
//! 4. `PrivilegedExecutor::execute` sur un thread, événements relayés au
//!    dialogue de reconstruction ;
//! 5. écran de fin ; rechargement des panneaux après un succès.

use std::time::{Duration, Instant, SystemTime};

use adw::prelude::*;
use gettextrs::gettext;
use glfos_core::contract::{ExecutionOptions, ExecutionOutcome, LastRebuild, PortError};
use glfos_core::usecase::{
    assemble, collect, read_wiring, validate_plan, AssembleError, AssembledPlan, MigrationChoices,
    PanelFailure, Whitelist,
};
use glfos_panel_api::{Event, EventSink, FileOp, PanelBackend, PanelError};
use glfos_ui_kit::diff::diff_lines;
use glfos_ui_kit::{
    interpret, show_error, FileChange, PanelChanges, RebuildDialog, ResultReport, SummaryDialog,
    UpdateWaitDialog,
};
use gtk::{gio, glib};

use crate::preflight::{self, PreflightReport};
use crate::window::Window;

/// Attente maximale d'une mise à jour glf-update (§5.9).
const UPDATE_WAIT_LIMIT: Duration = Duration::from_secs(2 * 60 * 60);

/// Clic sur **Appliquer**.
pub fn start(window: &Window) {
    if window.0.busy.replace(true) {
        return;
    }
    window.update_apply_sensitivity();
    let w = window.clone();
    glib::spawn_future_local(async move {
        let retry = run(&w).await;
        w.0.busy.set(false);
        w.update_apply_sensitivity();
        if retry {
            start(&w);
        }
    });
}

/// Message d'une liste d'erreurs de validation.
fn validation_text(errors: &[glfos_panel_api::ValidationError]) -> String {
    errors
        .iter()
        .map(|e| format!("• {}", e.message))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Étapes 1 à 3 : lecture du branchement, validation et collecte des
/// panneaux, assemblage, validation globale du plan. `None` si l'utilisateur
/// a été renvoyé à un panneau, si le plan est refusé ou si rien n'est à
/// appliquer (une erreur est alors affichée).
async fn build_plan(window: &Window) -> Option<AssembledPlan> {
    let ports = window.ports().clone();
    let descriptors = glfos_registry::descriptors();

    // Lecture du branchement hors du thread GTK.
    let state = {
        let ports = ports.clone();
        let descriptors = descriptors.clone();
        gio::spawn_blocking(move || read_wiring(ports.fs.as_ref(), &ports.paths, &descriptors))
            .await
    };
    let state = match state {
        Ok(Ok(state)) => state,
        Ok(Err(error)) => {
            show_error(
                &window.0.window,
                &gettext("The changes cannot be applied"),
                &gettext("The system configuration cannot be read."),
                Some(&error.to_string()),
            );
            return None;
        }
        Err(_) => return None,
    };

    // Collecte : validate(), contribution() et migrations de chaque panneau.
    let assembled = {
        let borrowed: Vec<_> = window.0.panels.iter().map(|s| s.backend.borrow()).collect();
        let collected = collect(
            borrowed.iter().map(|b| &**b as &dyn PanelBackend),
            &MigrationChoices::new(),
        );
        drop(borrowed);
        let submissions = match collected {
            Ok(submissions) => submissions,
            Err(failures) => {
                report_failures(window, &failures);
                return None;
            }
        };
        assemble(
            submissions,
            &descriptors,
            &state,
            window.0.comp.editor.as_ref(),
        )
    };
    let assembled = match assembled {
        Ok(plan) => plan,
        Err(AssembleError::Empty) => return None,
        Err(error) => {
            show_error(
                &window.0.window,
                &gettext("The changes cannot be applied"),
                &gettext("The application plan is invalid."),
                Some(&error.to_string()),
            );
            return None;
        }
    };

    // Validation globale (liste blanche, cohérence, syntaxe Nix). Pas de Nix
    // en mode démonstration.
    if window.0.comp.demo.is_none() {
        let plan = assembled.plan.clone();
        let nix = ports.nix.clone();
        let result = gio::spawn_blocking(move || {
            validate_plan(&plan, &Whitelist::new(&descriptors), nix.as_ref())
        })
        .await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(problems)) => {
                let detail = problems
                    .iter()
                    .map(|p| match (&p.panel, &p.path) {
                        (Some(panel), Some(path)) => format!("• {panel}, {path}: {}", p.message),
                        (None, Some(path)) => format!("• {path}: {}", p.message),
                        _ => format!("• {}", p.message),
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                show_error(
                    &window.0.window,
                    &gettext("The changes cannot be applied"),
                    &gettext("The application plan is invalid."),
                    Some(&detail),
                );
                return None;
            }
            Err(_) => return None,
        }
    }
    Some(assembled)
}

/// Renvoie l'utilisateur au premier panneau fautif et liste les problèmes.
fn report_failures(window: &Window, failures: &[PanelFailure]) {
    let Some(first) = failures.first() else {
        return;
    };
    window.focus_panel(first.panel);
    let title_of = |id: &str| {
        window
            .0
            .panels
            .iter()
            .find(|s| s.descriptor.id == id)
            .map(|s| s.title())
            .unwrap_or_else(|| id.to_owned())
    };
    let mut lines = Vec::new();
    for failure in failures {
        let detail = match &failure.error {
            PanelError::Invalid(errors) => validation_text(errors),
            other => other.to_string(),
        };
        lines.push(format!("{}\n{detail}", title_of(failure.panel)));
    }
    show_error(
        &window.0.window,
        &gettext("Some changes cannot be applied"),
        &format!(
            "{}\n\n{}",
            gettext("Fix the following problems, then apply again:"),
            lines.join("\n\n")
        ),
        None,
    );
}

/// Dialogue de confirmation ; vrai si `accept` est choisi.
async fn confirm(window: &Window, heading: &str, body: &str, accept: &str) -> bool {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_response("cancel", &gettext("_Cancel"));
    dialog.add_response("accept", accept);
    dialog.set_response_appearance("accept", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("accept"));
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(&window.0.window)).await == "accept"
}

/// Attend la fin d'une mise à jour glf-update en cours (§5.9). Vrai pour
/// continuer (mise à jour finie avec succès), faux sinon (annulation, échec,
/// délai dépassé : modifications gardées).
async fn wait_for_update(window: &Window, report: &PreflightReport) -> bool {
    let Ok(status) = &report.update else {
        return true;
    };
    let Some(running) = &status.running else {
        return true;
    };
    let dialog = UpdateWaitDialog::new();
    dialog.update(running.since, &running.progress);
    let (tx, rx) = async_channel::unbounded::<bool>();
    {
        let tx = tx.clone();
        dialog.connect_apply_when_finished(move || {
            let _ = tx.try_send(true);
        });
    }
    dialog.connect_cancel(move || {
        let _ = tx.try_send(false);
    });
    dialog.present(&window.0.window);

    let started = Instant::now();
    let updates = window.ports().updates.clone();
    let mut chosen = false;
    loop {
        glib::timeout_future(Duration::from_secs(2)).await;
        while let Ok(choice) = rx.try_recv() {
            if !choice {
                return false;
            }
            chosen = true;
        }
        if started.elapsed() > UPDATE_WAIT_LIMIT {
            dialog.close();
            show_error(
                &window.0.window,
                &gettext("The system update is taking too long"),
                &gettext("A GLF OS update has been running for more than 2 hours. Your changes are kept; apply them later."),
                None,
            );
            return false;
        }
        let u = updates.clone();
        let Ok(Ok(status)) = gio::spawn_blocking(move || u.status()).await else {
            continue;
        };
        match &status.running {
            Some(running) => dialog.update(running.since, &running.progress),
            None => {
                dialog.close();
                if let Some(LastRebuild::Failure(raw)) = &status.last_result {
                    show_error(
                        &window.0.window,
                        &gettext("The GLF OS update failed"),
                        &gettext("Your changes were not applied and are kept. Check the update, then apply again."),
                        Some(raw),
                    );
                    return false;
                }
                let _ = chosen;
                // La mise à jour a pu changer le système : relecture des
                // panneaux sans modification en attente ; ceux qui en ont
                // gardent leurs empreintes, vérifiées par le helper (§5.8).
                window.0.toaster.toast(&gettext(
                    "The GLF OS update is finished; your changes are now applied.",
                ));
                window.reload_all(true).await;
                return true;
            }
        }
    }
}

/// Déroulé complet ; vrai si l'utilisateur demande de réessayer.
async fn run(window: &Window) -> bool {
    let Some(plan) = build_plan(window).await else {
        return false;
    };

    // Vérifications hors du thread GTK.
    let preflight_port = window.preflight();
    let updates = window.ports().updates.clone();
    let report = match gio::spawn_blocking(move || preflight::run(&preflight_port, &updates)).await
    {
        Ok(report) => report,
        Err(_) => return false,
    };
    if !report.wiring.is_empty() {
        window.set_wiring(report.wiring.clone());
        let first = &report.wiring[0];
        show_error(
            &window.0.window,
            &gettext("Changes cannot be applied"),
            &first.message,
            first
                .path
                .as_ref()
                .map(|p| p.display().to_string())
                .as_deref(),
        );
        return false;
    }
    match &report.space {
        Ok(shortages) if !shortages.is_empty() => {
            show_error(
                &window.0.window,
                &gettext("Not enough disk space"),
                &preflight::space_message(shortages),
                None,
            );
            return false;
        }
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "disk space check failed"),
    }
    if !wait_for_update(window, &report).await {
        return false;
    }
    if let Ok(status) = &report.update {
        if let Some(next) = preflight::update_soon(status, SystemTime::now()) {
            let body = gettext("An automatic GLF OS update will start at {time}. If it starts during the application, the application will wait for it to finish.")
                .replace("{time}", &glfos_ui_kit::time::system_time_hm(next));
            if !confirm(
                window,
                &gettext("Automatic update soon"),
                &body,
                &gettext("_Apply"),
            )
            .await
            {
                return false;
            }
        }
    }
    if let Err(reason) = &report.online {
        tracing::info!(%reason, "offline");
        let body = gettext("No Internet connection was detected. The GLF OS update tool waits up to 10 minutes for the network before rebuilding, and fails without it.");
        if !confirm(
            window,
            &gettext("No Internet connection"),
            &body,
            &gettext("_Apply Anyway"),
        )
        .await
        {
            return false;
        }
    }
    execute(window, plan).await
}

/// Envoie les événements du helper au thread GTK.
struct ChannelSink(async_channel::Sender<Message>);

enum Message {
    Event(Event),
    Done(Result<ExecutionOutcome, PortError>),
}

impl EventSink for ChannelSink {
    fn emit(&mut self, event: Event) {
        let _ = self.0.send_blocking(Message::Event(event));
    }
}

/// Étapes 4 et 5 ; vrai si l'utilisateur demande de réessayer.
async fn execute(window: &Window, plan: AssembledPlan) -> bool {
    let dialog = RebuildDialog::new();
    dialog.present(&window.0.window);
    let rebuild = plan.plan.rebuild;
    let executor = window.ports().executor.clone();
    let options = ExecutionOptions {
        dry_run: window.0.comp.dry_run,
    };
    let (tx, rx) = async_channel::unbounded();
    // Thread dédié : une reconstruction peut durer longtemps (pas le pool de gio).
    let spawned = std::thread::Builder::new()
        .name("glfos-apply".into())
        .spawn(move || {
            let request = plan.request();
            let secrets = plan.secrets;
            let mut sink = ChannelSink(tx.clone());
            let outcome = executor.execute(&request, &secrets, options, &mut sink);
            drop(secrets); // effacés de la mémoire (zeroize)
            let _ = tx.send_blocking(Message::Done(outcome));
        });
    let outcome = if let Err(error) = spawned {
        Err(PortError::Other(error.to_string()))
    } else {
        let mut report = ResultReport::default();
        let mut started = false;
        let outcome = loop {
            match rx.recv().await {
                Ok(Message::Event(event)) => {
                    if !started {
                        started = true;
                        dialog.set_status(&gettext("Applying the changes…"));
                    }
                    report.record(&event);
                    dialog.push_event(&event);
                }
                Ok(Message::Done(outcome)) => break outcome,
                Err(_) => break Err(PortError::Other("the application thread stopped".into())),
            }
        };
        let end = interpret(&outcome, &report, rebuild);
        return finish(window, &dialog, end).await;
    };
    let end = interpret(&outcome, &ResultReport::default(), rebuild);
    finish(window, &dialog, end).await
}

async fn finish(window: &Window, dialog: &RebuildDialog, end: glfos_ui_kit::ApplyEnd) -> bool {
    let (tx, rx) = async_channel::bounded::<Choice>(1);
    let send = |choice: Choice| {
        let tx = tx.clone();
        move || {
            let _ = tx.try_send(choice);
        }
    };
    dialog.connect_reboot(send(Choice::Reboot));
    dialog.connect_reload(send(Choice::Reload));
    dialog.connect_retry(send(Choice::Retry));
    {
        let tx = tx.clone();
        dialog.connect_closed(move || {
            let _ = tx.try_send(Choice::Close);
        });
    }
    dialog.finish(&end);
    if end.reload_all {
        window.reload_all(false).await;
    }
    window.schedule_pending_update();
    if end.kind == glfos_ui_kit::EndKind::Cancelled {
        return false;
    }
    match rx.recv().await {
        Ok(Choice::Reboot) => {
            reboot(window);
            false
        }
        Ok(Choice::Reload) => {
            window.reload_all(false).await;
            false
        }
        Ok(Choice::Retry) => true,
        _ => false,
    }
}

#[derive(Debug, Clone, Copy)]
enum Choice {
    Reboot,
    Reload,
    Retry,
    Close,
}

/// « Redémarrer maintenant » (§5.4) : logind par D-Bus, en asynchrone. Simulé
/// en démo et dans un bac à sable de test (jamais de vrai redémarrage).
pub fn reboot(window: &Window) {
    if window.0.comp.is_simulated() {
        window
            .0
            .toaster
            .toast(&gettext("Restart simulated (demonstration or test mode)."));
        return;
    }
    let w = window.clone();
    glib::spawn_future_local(async move {
        let result = async {
            let bus = gio::bus_get_future(gio::BusType::System).await?;
            bus.call_future(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "Reboot",
                Some(&(true,).to_variant()),
                None,
                gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
                -1,
            )
            .await
        }
        .await;
        if let Err(error) = result {
            show_error(
                &w.0.window,
                &gettext("The computer cannot be restarted"),
                &gettext("Restart it from the system menu."),
                Some(&error.to_string()),
            );
        }
    });
}

/// **Annuler** : confirmation, puis `discard()` de chaque panneau.
pub fn confirm_discard(window: &Window) {
    let w = window.clone();
    glib::spawn_future_local(async move {
        let body = glfos_ui_kit::pending_bar::count_text(w.pending_count());
        let dialog =
            adw::AlertDialog::new(Some(&gettext("Discard all pending changes?")), Some(&body));
        dialog.add_response("cancel", &gettext("_Cancel"));
        dialog.add_response("discard", &gettext("_Discard"));
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        if dialog.choose_future(Some(&w.0.window)).await != "discard" {
            return;
        }
        for slot in &w.0.panels {
            if slot.has_pending() {
                slot.backend.borrow_mut().discard();
                slot.refresh_view();
            }
        }
        w.schedule_pending_update();
        w.0.toaster.toast(&gettext("Pending changes discarded"));
    });
}

/// **Voir** : résumé par panneau, puis diff des fichiers générés (lecture
/// des fichiers actuels hors du thread GTK).
pub fn show_summary(window: &Window) {
    let mut panels = Vec::new();
    let mut ops: Vec<FileOp> = Vec::new();
    let mut rebuild = glfos_panel_api::RebuildMode::None;
    let mut errors = Vec::new();
    for slot in window.0.panels.iter().filter(|s| s.has_pending()) {
        let backend = slot.backend.borrow();
        panels.push(PanelChanges {
            title: slot.title(),
            icon_name: slot.descriptor.icon_name.to_owned(),
            changes: backend.pending_summary(),
        });
        for migration in backend.migrations() {
            if let Ok(m) = migration.operations(&[]) {
                ops.extend(m);
            }
        }
        // Les secrets de la contribution ne sont pas utilisés (jamais affichés).
        match backend.contribution() {
            Ok(c) => {
                rebuild = rebuild.max(c.rebuild);
                ops.extend(c.files);
            }
            Err(e) => errors.push(format!("{}: {e}", slot.title())),
        }
    }
    let dialog = SummaryDialog::new(&panels, rebuild);
    dialog.present(&window.0.window);
    let ports = window.ports().clone();
    glib::spawn_future_local(async move {
        let files = gio::spawn_blocking(move || {
            let mut out = Vec::new();
            for op in ops {
                let real = ports.paths.nixos_file(op.path());
                let (diff, note) = match &op {
                    FileOp::Write { content, .. } => {
                        let current = ports.fs.read(&real).map_err(|e| e.to_string())?;
                        let current = current.map(|b| String::from_utf8_lossy(&b).into_owned());
                        (Some(diff_lines(current.as_deref(), content)), None)
                    }
                    FileOp::Delete { .. } => (None, Some(gettext("The file will be deleted"))),
                    FileOp::EditRegion {
                        region, content, ..
                    } => (
                        Some(diff_lines(None, content)),
                        Some(gettext("Region “{region}”").replace("{region}", region)),
                    ),
                    FileOp::AddImport { import, .. } => (
                        None,
                        Some(gettext("Import added: {import}").replace("{import}", import)),
                    ),
                    FileOp::RemoveImport { import, .. } => (
                        None,
                        Some(gettext("Import removed: {import}").replace("{import}", import)),
                    ),
                    FileOp::RemoveBlock { block, .. } => (
                        None,
                        Some(gettext("Block removed: {block}").replace("{block}", block)),
                    ),
                    FileOp::EditKeys {
                        section,
                        set,
                        remove,
                        ..
                    } => {
                        let lines: Vec<String> = remove
                            .iter()
                            .map(|k| format!("- {k}"))
                            .chain(set.iter().map(|(k, v)| match v {
                                glfos_panel_api::KeyValue::Bool(b) => format!("+ {k} = {b}"),
                                glfos_panel_api::KeyValue::Text(t) => format!("+ {k} = {t}"),
                            }))
                            .collect();
                        (
                            Some(diff_lines(None, &lines.join("\n"))),
                            Some(
                                gettext("Settings: {section}")
                                    .replace("{section}", section.as_str()),
                            ),
                        )
                    }
                };
                out.push(FileChange {
                    path: real.display().to_string(),
                    op: op.kind().to_owned(),
                    diff,
                    note,
                });
            }
            Ok::<_, String>(out)
        })
        .await
        .unwrap_or_else(|_| Err("reading task stopped".into()));
        let files = match (files, errors.is_empty()) {
            (Ok(f), true) => Ok(f),
            (Ok(_), false) => Err(errors.join("\n")),
            (Err(e), _) => Err(e),
        };
        dialog.set_files(files);
    });
}
