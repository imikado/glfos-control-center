//! Dialogue « Mise à jour en cours » (spec §5.9, clic sur **Appliquer**
//! pendant un glf-update) : progression, **Appliquer à la fin** ou **Annuler**.
//!
//! Le mot de passe n'est demandé qu'après la fin de la mise à jour : ce
//! dialogue n'appelle rien lui-même, la fenêtre surveille la fin et relance
//! l'application.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;

use crate::ansi::clean_log_line;
use crate::time::system_time_hm;

/// Texte du bandeau global (§5.9).
pub fn banner_text(since: Option<std::time::SystemTime>) -> String {
    match since {
        Some(since) => gettext(
            "A GLF OS update has been running since {time}. You can prepare your changes; they can be applied when it finishes.",
        )
        .replace("{time}", &system_time_hm(since)),
        None => gettext(
            "A GLF OS update is running. You can prepare your changes; they can be applied when it finishes.",
        ),
    }
}

type Callback = Rc<RefCell<Option<Box<dyn Fn()>>>>;

/// Dialogue d'attente d'une mise à jour.
#[derive(Clone)]
pub struct UpdateWaitDialog {
    dialog: adw::Dialog,
    since: gtk::Label,
    progress: gtk::Label,
    spinner: adw::Spinner,
    apply: gtk::Button,
    waiting: Rc<Cell<bool>>,
    on_apply: Callback,
    on_cancel: Callback,
}

impl Default for UpdateWaitDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateWaitDialog {
    /// Dialogue prêt à afficher.
    pub fn new() -> Self {
        let dialog = adw::Dialog::builder()
            .title(gettext("Update in Progress"))
            .content_width(560)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        let heading = gtk::Label::builder()
            .label(gettext(
                "A GLF OS update is running. Your changes can be applied when it finishes; your password will be asked at that moment.",
            ))
            .wrap(true)
            .xalign(0.0)
            .build();
        let since = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label"])
            .build();
        let spinner = adw::Spinner::new();
        spinner.set_visible(false);
        let progress = gtk::Label::builder()
            .xalign(0.0)
            .yalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .selectable(true)
            .css_classes(["monospace", "caption"])
            .build();
        progress.set_accessible_role(gtk::AccessibleRole::Status);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&progress)
            .min_content_height(120)
            .max_content_height(200)
            .css_classes(["card"])
            .build();
        let buttons = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .halign(gtk::Align::End)
            .build();
        let cancel = gtk::Button::builder()
            .label(gettext("_Cancel"))
            .use_underline(true)
            .tooltip_text(gettext(
                "Keep the changes pending and do not apply them now",
            ))
            .css_classes(["pill"])
            .build();
        let apply = gtk::Button::builder()
            .label(gettext("_Apply When Finished"))
            .use_underline(true)
            .css_classes(["pill", "suggested-action"])
            .build();
        buttons.append(&spinner);
        buttons.append(&cancel);
        buttons.append(&apply);
        for w in [
            heading.upcast_ref::<gtk::Widget>(),
            since.upcast_ref(),
            scrolled.upcast_ref(),
            buttons.upcast_ref(),
        ] {
            body.append(w);
        }
        toolbar.set_content(Some(&body));
        dialog.set_child(Some(&toolbar));

        let this = UpdateWaitDialog {
            dialog,
            since,
            progress,
            spinner,
            apply,
            waiting: Rc::new(Cell::new(false)),
            on_apply: Rc::new(RefCell::new(None)),
            on_cancel: Rc::new(RefCell::new(None)),
        };
        {
            let this2 = this.clone();
            this.apply.connect_clicked(move |_| {
                this2.waiting.set(true);
                this2.apply.set_sensitive(false);
                this2.spinner.set_visible(true);
                this2
                    .since
                    .set_label(&gettext("Waiting for the update to finish…"));
                if let Some(cb) = this2.on_apply.borrow().as_ref() {
                    cb();
                }
            });
        }
        {
            let dialog = this.dialog.clone();
            let on_cancel = this.on_cancel.clone();
            cancel.connect_clicked(move |_| {
                dialog.force_close();
                if let Some(cb) = on_cancel.borrow().as_ref() {
                    cb();
                }
            });
        }
        {
            // Fermer par Échap = Annuler.
            let on_cancel = this.on_cancel.clone();
            this.dialog.connect_closed(move |_| {
                if let Some(cb) = on_cancel.borrow_mut().take() {
                    cb();
                }
            });
        }
        this
    }

    /// Met à jour l'heure de début et la progression (dernières lignes du journal).
    pub fn update(&self, since: Option<std::time::SystemTime>, progress: &[String]) {
        if !self.waiting.get() {
            self.since
                .set_label(&crate::text::gtk_text(&banner_text(since)));
        }
        let lines: Vec<String> = progress.iter().map(|l| clean_log_line(l)).collect();
        self.progress
            .set_label(&crate::text::gtk_text(&lines.join("\n")));
    }

    /// Vrai si l'utilisateur a choisi **Appliquer à la fin**.
    pub fn is_waiting(&self) -> bool {
        self.waiting.get()
    }

    /// **Appliquer à la fin**.
    pub fn connect_apply_when_finished(&self, f: impl Fn() + 'static) {
        *self.on_apply.borrow_mut() = Some(Box::new(f));
    }

    /// **Annuler** (ou fermeture du dialogue).
    pub fn connect_cancel(&self, f: impl Fn() + 'static) {
        *self.on_cancel.borrow_mut() = Some(Box::new(f));
    }

    /// Ferme sans appeler **Annuler** (fin de la mise à jour).
    pub fn close(&self) {
        self.on_cancel.borrow_mut().take();
        self.dialog.force_close();
    }

    /// Affiche le dialogue au-dessus de `parent`.
    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.dialog.present(Some(parent));
    }
}
