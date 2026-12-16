//! Affichage des problèmes d'un panneau (`Degraded`, prérequis manquants,
//! modifications manuelles reprises ; spec §4.3, §5.8 « Pannes de lecture »).
//!
//! Chaque problème montre son message, le chemin du fichier et le détail
//! technique replié. La gravité est dite par une icône **et** un mot
//! (« Error », « Warning »), jamais par la seule couleur (§7).

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_api::{Issue, Severity};

/// Icône et libellé d'une gravité.
pub fn severity_label(severity: Severity) -> (&'static str, String) {
    match severity {
        Severity::Error => ("dialog-error-symbolic", gettext("Error")),
        Severity::Warning => ("dialog-warning-symbolic", gettext("Warning")),
        Severity::Info => ("dialog-information-symbolic", gettext("Information")),
    }
}

/// Une ligne par problème, dans un groupe intitulé `title`.
pub fn issues_group(title: &str, issues: &[Issue]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(crate::text::markup(title))
        .build();
    for issue in issues {
        group.add(&issue_row(issue));
    }
    group
}

/// Ligne d'un problème : message, chemin, détail dépliable.
pub fn issue_row(issue: &Issue) -> gtk::Widget {
    let (icon_name, severity) = severity_label(issue.severity);
    let subtitle = match &issue.path {
        Some(path) => format!("{severity} — {}", path.display()),
        None => severity.clone(),
    };
    let icon = gtk::Image::from_icon_name(icon_name);
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    match issue.severity {
        Severity::Error => icon.add_css_class("error"),
        Severity::Warning => icon.add_css_class("warning"),
        Severity::Info => icon.add_css_class("accent"),
    }
    match issue.detail.as_deref().filter(|d| !d.trim().is_empty()) {
        Some(detail) => {
            let row = adw::ExpanderRow::builder()
                .title(crate::text::markup(&issue.message).as_str())
                .subtitle(crate::text::markup(&subtitle).as_str())
                .build();
            row.add_prefix(&icon);
            let label = gtk::Label::builder()
                .label(crate::text::gtk_text(detail))
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .selectable(true)
                .margin_top(6)
                .margin_bottom(6)
                .margin_start(12)
                .margin_end(12)
                .css_classes(["monospace", "caption"])
                .build();
            row.add_row(&label);
            row.upcast()
        }
        None => {
            let row = adw::ActionRow::builder()
                .title(crate::text::markup(&issue.message).as_str())
                .subtitle(crate::text::markup(&subtitle).as_str())
                .subtitle_selectable(true)
                .build();
            row.add_prefix(&icon);
            row.upcast()
        }
    }
}
