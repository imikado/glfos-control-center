#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Widgets communs sans affichage (TEST-20, spec §3.3, §5.9, §7, §8.2).
//!
//! Porte `rebuild_output_test.py` de glfos-nix-samba : journal complet pour
//! chaque code de sortie, journal stable après la fin, bouton Fermer actif,
//! « Redémarrer » seulement en cas de succès.

mod common;

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use common::*;
use glfos_core::contract::ExecutionOutcome;
use glfos_core::entity::HelperExit;
use glfos_panel_api::{
    ChangeDescription, ChangeKind, Event, LogStream, RebuildMode, ResultStatus, WaitReason,
};
use glfos_ui_kit::diff::DiffLine;
use glfos_ui_kit::{
    interpret, FileChange, PanelChanges, PendingBar, RebuildDialog, ResultReport, SummaryDialog,
    UpdateWaitDialog,
};

#[test]
fn widgets_headless() {
    run_scenarios(&[
        ("pending_bar_counter_and_signals", pending_bar),
        ("summary_lists_changes_and_diff", summary),
        ("rebuild_log_for_each_exit_code", rebuild_exit_codes),
        ("rebuild_log_is_stable_after_end", rebuild_stable),
        ("rebuild_cannot_close_while_running", rebuild_not_closable),
        ("rebuild_waiting_event", rebuild_waiting),
        ("update_wait_dialog", update_wait),
        ("ansi_is_removed_from_log", ansi_log),
    ]);
}

fn pending_bar() {
    let win = host_window();
    let bar = PendingBar::new();
    win.set_content(Some(bar.widget()));
    let (v, d, a) = (
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
    );
    {
        let v = v.clone();
        bar.connect_view(move || v.set(v.get() + 1));
        let d = d.clone();
        bar.connect_discard(move || d.set(d.get() + 1));
        let a = a.clone();
        bar.connect_apply(move || a.set(a.get() + 1));
    }
    bar.set_count(0);
    assert!(!bar.widget().reveals_child(), "hidden at zero");
    bar.set_count(3);
    pump(50);
    assert!(bar.widget().reveals_child());
    assert!(has_text(bar.widget(), "3 pending changes"));
    bar.set_count(1);
    assert!(has_text(bar.widget(), "1 pending change"));
    pump(400);
    click(&find_button(bar.widget(), "View").unwrap());
    click(&find_button(bar.widget(), "Discard").unwrap());
    click(&find_button(bar.widget(), "Apply").unwrap());
    assert_eq!((v.get(), d.get(), a.get()), (1, 1, 1));
    bar.set_apply_enabled(false, Some("helper not found"));
    let apply = find_button(bar.widget(), "Apply").unwrap();
    assert!(!apply.is_sensitive());
    assert_eq!(apply.tooltip_text().unwrap(), "helper not found");
    bar.set_apply_enabled(true, None);
    assert!(apply.is_sensitive());
    win.destroy();
}

fn summary() {
    let win = host_window();
    let panels = [PanelChanges {
        title: "Demo".into(),
        icon_name: "applications-system-symbolic".into(),
        changes: vec![
            ChangeDescription::new(ChangeKind::Added, "Rule SSH added"),
            ChangeDescription::new(ChangeKind::Removed, "Rule FTP removed"),
        ],
    }];
    let dialog = SummaryDialog::new(&panels, RebuildMode::Switch);
    dialog.present(&win);
    pump(300);
    assert!(has_text(&win, "Rule SSH added"));
    assert!(has_text(&win, "Rule FTP removed"));
    assert!(has_text(&win, "Reading the current files"));
    dialog.set_files(Ok(vec![FileChange {
        path: "/etc/nixos/GLF-Apps/demo/demo.nix".into(),
        op: "write".into(),
        diff: Some(vec![
            DiffLine::Same("a".into()),
            DiffLine::Added("b".into()),
            DiffLine::Removed("c".into()),
        ]),
        note: None,
    }]));
    pump(100);
    assert!(has_text(&win, "demo.nix"));
    assert!(!has_text(&win, "Reading the current files"));
    let boot = SummaryDialog::new(&panels, RebuildMode::Boot);
    boot.set_files(Err("permission denied".into()));
    boot.present(&win);
    pump(300);
    assert!(has_text(&win, "could not be read"));
    win.destroy();
}

fn report_with(status: ResultStatus, reason: Option<&str>, reboot: bool) -> ResultReport {
    let mut r = ResultReport::default();
    r.record(&Event::Result {
        status,
        reboot_required: reboot,
        reason: reason.map(String::from),
        message: Some("helper message".into()),
    });
    r
}

fn run_dialog(
    code: i32,
    report: &ResultReport,
    mode: RebuildMode,
) -> (adw::ApplicationWindow, RebuildDialog) {
    let win = host_window();
    let dialog = RebuildDialog::new();
    dialog.present(&win);
    pump(300);
    assert!(dialog.is_running());
    let close = find_button(&win, "Close").unwrap();
    assert!(!close.is_sensitive(), "Close is inactive while running");
    dialog.push_event(&Event::Step {
        id: "rebuild".into(),
        label: "Rebuilding".into(),
    });
    for i in 0..30 {
        dialog.push_event(&Event::Log {
            stream: LogStream::Stdout,
            line: format!("line {i}"),
        });
    }
    let outcome = Ok(ExecutionOutcome::Exited(
        HelperExit::from_code(code).unwrap(),
    ));
    dialog.finish(&interpret(&outcome, report, mode));
    pump(100);
    (win, dialog)
}

fn rebuild_exit_codes() {
    // 0 : succès, Redémarrer seulement en mode boot.
    let ok = report_with(ResultStatus::Success, None, false);
    let (win, d) = run_dialog(0, &ok, RebuildMode::Switch);
    assert!(!d.is_running());
    assert!(has_text(&win, "line 29"), "full log is kept");
    assert!(is_usable(&find_button(&win, "Close").unwrap()));
    assert!(!find_button(&win, "Restart Now").unwrap().is_visible());
    win.destroy();

    let (win, _d) = run_dialog(0, &ok, RebuildMode::Boot);
    assert!(find_button(&win, "Restart Now").unwrap().is_visible());
    assert!(has_text(&win, "Later"));
    win.destroy();

    // 1 : échec, journal complet, Copier le rapport, pas de redémarrage.
    let failed = report_with(ResultStatus::Failure, Some("rebuild_failed"), false);
    let (win, _d) = run_dialog(1, &failed, RebuildMode::Switch);
    assert!(has_text(&win, "line 0") && has_text(&win, "line 29"));
    assert!(find_button(&win, "Copy Report").unwrap().is_visible());
    assert!(!find_button(&win, "Restart Now").unwrap().is_visible());
    assert!(is_usable(&find_button(&win, "Close").unwrap()));
    win.destroy();

    // 3 : conflit, proposer de recharger.
    let conflict = report_with(ResultStatus::Refused, Some("stale_fingerprint"), false);
    let (win, _d) = run_dialog(3, &conflict, RebuildMode::Switch);
    assert!(find_button(&win, "Reload Panels").unwrap().is_visible());
    win.destroy();

    // 126 : authentification annulée, dialogue fermé sans message.
    let win = host_window();
    let d = RebuildDialog::new();
    let closed = Rc::new(Cell::new(false));
    let c = closed.clone();
    d.connect_closed(move || c.set(true));
    d.present(&win);
    pump(300);
    d.finish(&interpret(
        &Ok(ExecutionOutcome::AuthenticationCancelled),
        &ResultReport::default(),
        RebuildMode::Switch,
    ));
    pump(300);
    assert!(closed.get(), "cancelled authentication closes the dialog");
    win.destroy();
}

fn rebuild_stable() {
    let ok = report_with(ResultStatus::Success, None, false);
    let (win, d) = run_dialog(0, &ok, RebuildMode::Switch);
    // Des lignes tardives du flux ne doivent pas faire disparaître le journal.
    d.push_event(&Event::Log {
        stream: LogStream::Stderr,
        line: "late line".into(),
    });
    pump(100);
    assert!(has_text(&win, "line 0") && has_text(&win, "late line"));
    win.destroy();
}

fn rebuild_not_closable() {
    let win = host_window();
    let d = RebuildDialog::new();
    d.present(&win);
    pump(300);
    assert!(d.is_running());
    assert!(!find_button(&win, "Close").unwrap().is_sensitive());
    win.destroy();
}

fn rebuild_waiting() {
    let win = host_window();
    let d = RebuildDialog::new();
    d.present(&win);
    pump(300);
    d.push_event(&Event::Waiting {
        reason: WaitReason::GlfUpdateRunning,
        since: Some(1_700_000_000),
        detail: Some("building system".into()),
    });
    pump(100);
    assert!(label_visible(&win, "A GLF OS update is running"));
    assert!(has_text(&win, "Waiting for the GLF OS update"));
    d.push_event(&Event::Step {
        id: "rebuild".into(),
        label: "Rebuilding".into(),
    });
    pump(50);
    assert!(
        !label_visible(&win, "A GLF OS update is running"),
        "waiting notice disappears"
    );
    d.push_event(&Event::Waiting {
        reason: WaitReason::GlfUpdateRetry,
        since: None,
        detail: None,
    });
    assert!(has_text(&win, "will be retried"));
    win.destroy();
}

fn update_wait() {
    let win = host_window();
    let d = UpdateWaitDialog::new();
    let applied = Rc::new(Cell::new(0));
    let cancelled = Rc::new(Cell::new(0));
    let (a, c) = (applied.clone(), cancelled.clone());
    d.connect_apply_when_finished(move || a.set(a.get() + 1));
    d.connect_cancel(move || c.set(c.get() + 1));
    d.present(&win);
    d.update(
        Some(std::time::SystemTime::now()),
        &["Building…".into(), "\u{1b}[32mdone\u{1b}[0m".into()],
    );
    pump(300);
    assert!(has_text(&win, "A GLF OS update has been running since"));
    assert!(has_text(&win, "Building…"));
    assert!(!all_texts(&win).iter().any(|t| t.contains('\u{1b}')));
    assert!(!d.is_waiting());
    click(&find_button(&win, "Apply When Finished").unwrap());
    assert!(d.is_waiting());
    assert_eq!(applied.get(), 1);
    // Fin de la mise à jour : fermeture sans « Annuler ».
    d.close();
    pump(300);
    assert_eq!(cancelled.get(), 0);
    win.destroy();
}

fn ansi_log() {
    let win = host_window();
    let d = RebuildDialog::new();
    d.present(&win);
    pump(200);
    d.append_log("\u{1b}[1;31merror:\u{1b}[0m boom");
    pump(50);
    assert!(has_text(&win, "error: boom"));
    assert!(!all_texts(&win).iter().any(|t| t.contains('\u{1b}')));
    win.destroy();
}
