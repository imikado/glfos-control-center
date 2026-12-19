//! Résumé des modifications en attente, bouton **Voir** (spec §3.3 point 3) :
//! changements lisibles par panneau, puis diff des fichiers générés.
//!
//! Aucun secret n'y figure : seuls les `ChangeDescription` des panneaux et
//! le contenu des fichiers (qui n'en portent jamais, §8.1) sont affichés.

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_api::{ChangeDescription, ChangeKind, RebuildMode};

use crate::diff::{render_unified, stats, DiffLine};

/// Modifications d'un panneau.
#[derive(Debug, Clone)]
pub struct PanelChanges {
    /// Titre du panneau, traduit.
    pub title: String,
    /// Icône du panneau.
    pub icon_name: String,
    /// Changements lisibles.
    pub changes: Vec<ChangeDescription>,
}

/// Un fichier que l'application va modifier.
#[derive(Debug, Clone)]
pub struct FileChange {
    /// Chemin réel affiché.
    pub path: String,
    /// Opération (`write`, `delete`, `edit_region`…).
    pub op: String,
    /// Diff, si l'opération porte un contenu complet.
    pub diff: Option<Vec<DiffLine>>,
    /// Remarque (import ajouté, bloc retiré…).
    pub note: Option<String>,
}

/// Libellé traduit d'une nature de changement : le mot porte l'information,
/// l'icône l'appuie (§7).
pub fn kind_label(kind: ChangeKind) -> (&'static str, String) {
    match kind {
        ChangeKind::Added => ("list-add-symbolic", gettext("Added")),
        ChangeKind::Modified => ("document-edit-symbolic", gettext("Modified")),
        ChangeKind::Removed => ("list-remove-symbolic", gettext("Removed")),
        ChangeKind::Migration => ("view-refresh-symbolic", gettext("Migration")),
    }
}

/// Phrase décrivant le mode de reconstruction.
pub fn rebuild_text(mode: RebuildMode) -> String {
    match mode {
        RebuildMode::None => gettext("No system rebuild is needed."),
        RebuildMode::Switch => {
            gettext("The system will be rebuilt and the changes activated immediately.")
        }
        RebuildMode::Boot => {
            gettext("The system will be rebuilt; the changes take effect at the next restart.")
        }
    }
}

/// Dialogue de résumé.
pub struct SummaryDialog {
    dialog: adw::Dialog,
    files_group: adw::PreferencesGroup,
    files_placeholder: adw::ActionRow,
}

impl SummaryDialog {
    /// Construit le résumé ; les fichiers arrivent ensuite par
    /// [`SummaryDialog::set_files`] (leur lecture se fait hors du thread GTK).
    pub fn new(panels: &[PanelChanges], rebuild: RebuildMode) -> Self {
        let dialog = adw::Dialog::builder()
            .title(gettext("Pending Changes"))
            .content_width(640)
            .content_height(560)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        let page = adw::PreferencesPage::new();

        let mode = adw::PreferencesGroup::new();
        let mode_row = adw::ActionRow::builder()
            .title(crate::text::markup(&rebuild_text(rebuild)).as_str())
            .build();
        let icon = gtk::Image::from_icon_name(match rebuild {
            RebuildMode::Boot => "system-reboot-symbolic",
            _ => "emblem-system-symbolic",
        });
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        mode_row.add_prefix(&icon);
        mode.add(&mode_row);
        page.add(&mode);

        for panel in panels {
            let group = adw::PreferencesGroup::builder()
                .title(crate::text::markup(&panel.title).as_str())
                .build();
            for change in &panel.changes {
                group.add(&change_row(change));
            }
            page.add(&group);
        }

        let files_group = adw::PreferencesGroup::builder()
            .title(gettext("Generated Files"))
            .description(gettext(
                "Files of /etc/nixos that will be written. Lines starting with + are added, lines starting with - are removed.",
            ))
            .build();
        let files_placeholder = adw::ActionRow::builder()
            .title(gettext("Reading the current files…"))
            .build();
        files_group.add(&files_placeholder);
        page.add(&files_group);

        toolbar.set_content(Some(&page));
        dialog.set_child(Some(&toolbar));
        SummaryDialog {
            dialog,
            files_group,
            files_placeholder,
        }
    }

    /// Affiche les fichiers et leurs diffs, ou l'erreur de lecture.
    pub fn set_files(&self, files: Result<Vec<FileChange>, String>) {
        match files {
            Ok(files) if files.is_empty() => {
                self.files_placeholder
                    .set_title(&gettext("No configuration file is modified."));
            }
            Ok(files) => {
                self.files_group.remove(&self.files_placeholder);
                for file in files {
                    self.files_group.add(&file_row(&file));
                }
            }
            Err(error) => {
                self.files_placeholder
                    .set_title(&gettext("The current files could not be read."));
                self.files_placeholder
                    .set_subtitle(&crate::text::markup(&error));
            }
        }
    }

    /// Affiche le dialogue au-dessus de `parent`.
    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.dialog.present(Some(parent));
    }
}

fn change_row(change: &ChangeDescription) -> gtk::Widget {
    // Un gabarit ou un message venu d'un backend peut contenir un NUL :
    // gettext paniquerait (BUG-QA-03-004).
    let translate = |s: &str| gettext(crate::text::gtk_text(s).as_ref());
    let (icon_name, kind) = kind_label(change.kind);
    let icon = gtk::Image::from_icon_name(icon_name);
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    let subtitle = match change.localized_detail(translate) {
        Some(detail) => format!("{kind} — {detail}"),
        None => kind,
    };
    let row = adw::ActionRow::builder()
        .title(crate::text::markup(&change.localized(translate)).as_str())
        .subtitle(crate::text::markup(&subtitle).as_str())
        .subtitle_selectable(true)
        .build();
    row.add_prefix(&icon);
    row.upcast()
}

fn file_row(file: &FileChange) -> gtk::Widget {
    let op = match file.op.as_str() {
        "write" => gettext("Write"),
        "delete" => gettext("Delete"),
        "edit_region" => gettext("Edit region"),
        "add_import" => gettext("Add import"),
        "remove_import" => gettext("Remove import"),
        "remove_block" => gettext("Remove block"),
        other => other.to_owned(),
    };
    let mut subtitle = op;
    if let Some(diff) = &file.diff {
        let (added, removed) = stats(diff);
        subtitle.push_str(&format!(" — +{added} −{removed}"));
    }
    if let Some(note) = &file.note {
        subtitle.push_str(&format!(" — {note}"));
    }
    let row = adw::ExpanderRow::builder()
        .title(crate::text::markup(&file.path).as_str())
        .subtitle(crate::text::markup(&subtitle).as_str())
        .build();
    let text = match &file.diff {
        Some(diff) => render_unified(diff, 3),
        None => file.note.clone().unwrap_or_default(),
    };
    let label = gtk::Label::builder()
        .label(if text.is_empty() {
            gettext("No change in content.")
        } else {
            crate::text::gtk_text(&text).into_owned()
        })
        .xalign(0.0)
        .selectable(true)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::Char)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(12)
        .margin_end(12)
        .css_classes(["monospace", "caption"])
        .build();
    row.add_row(&label);
    row.upcast()
}
