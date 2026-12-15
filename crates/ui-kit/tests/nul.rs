#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Un octet NUL dans un texte ne fait jamais paniquer GTK (BUG-QA-03-004) :
//! chaque constructeur de `ui-kit` reçoit `"a\0b"`.

mod common;

use common::*;
use glfos_panel_api::{ChangeDescription, ChangeKind, Event, Issue, RebuildMode, Severity};
use glfos_ui_kit::diff::DiffLine;
use glfos_ui_kit::{
    FileChange, PanelChanges, PendingBar, RebuildDialog, SummaryDialog, Toaster, UpdateWaitDialog,
    ValidatedEntryRow,
};

const NUL: &str = "a\0b";

#[test]
fn nul_never_panics() {
    run_scenarios(&[
        ("issues", issues),
        ("form", form),
        ("toast_and_error_dialog", toast_and_error),
        ("summary", summary),
        ("rebuild_dialog", rebuild),
        ("update_and_pending", update_and_pending),
    ]);
}

fn issues() {
    let mut issue = Issue::new(Severity::Warning, NUL);
    issue.path = Some(std::path::PathBuf::from(NUL));
    let plain = glfos_ui_kit::issues::issue_row(&issue);
    issue.detail = Some(NUL.into());
    let expander = glfos_ui_kit::issues::issue_row(&issue);
    let group = glfos_ui_kit::issues::issues_group(NUL, &[issue]);
    assert!(has_text(&expander, "ab"));
    drop((plain, group));
}

fn form() {
    let row = ValidatedEntryRow::new(NUL, |_| Err(NUL.to_owned()));
    row.set_text(NUL);
    assert_eq!(row.text(), "ab");
}

fn toast_and_error() {
    let win = host_window();
    let toaster = Toaster::new();
    toaster.toast(NUL);
    toaster.toast_with_action(NUL, NUL, || {});
    glfos_ui_kit::show_error(&win, NUL, NUL, Some(NUL));
    pump(100);
}

fn summary() {
    let win = host_window();
    let mut change = ChangeDescription::new(ChangeKind::Added, NUL);
    change.detail = Some(NUL.into());
    let panels = [PanelChanges {
        title: NUL.into(),
        icon_name: "applications-system-symbolic".into(),
        changes: vec![change],
    }];
    let dialog = SummaryDialog::new(&panels, RebuildMode::Switch);
    dialog.present(&win);
    dialog.set_files(Ok(vec![FileChange {
        path: NUL.into(),
        op: NUL.into(),
        diff: Some(vec![DiffLine::Added(NUL.into())]),
        note: Some(NUL.into()),
    }]));
    dialog.set_files(Err(NUL.into()));
    pump(100);
}

fn rebuild() {
    let win = host_window();
    let dialog = RebuildDialog::new();
    dialog.present(&win);
    dialog.set_status(NUL);
    dialog.append_log(NUL);
    dialog.push_event(&Event::Step {
        id: NUL.into(),
        label: NUL.into(),
    });
    dialog.push_event(&Event::Warning {
        code: NUL.into(),
        message: NUL.into(),
        panel: None,
    });
    pump(100);
}

fn update_and_pending() {
    let win = host_window();
    let dialog = UpdateWaitDialog::new();
    dialog.present(&win);
    dialog.update(None, &[NUL.to_owned(), NUL.to_owned()]);
    let bar = PendingBar::new();
    bar.set_apply_enabled(false, Some(NUL));
    pump(100);
}
