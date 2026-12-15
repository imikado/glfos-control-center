//! Dialogue de reconstruction (spec §3.3 point 4, §5.3, §7) : non fermable
//! tant que le helper tourne, journal en direct (séquences ANSI retirées),
//! étapes, attentes de glf-update, puis écran de fin.
//!
//! Porté du comportement de `rebuild_dialog.py` (glfos-nix-samba) et du flux
//! de glf-customizer. Le dialogue ne lance rien lui-même : la fenêtre lui
//! transmet les événements du helper ([`RebuildDialog::push_event`]) puis la
//! fin interprétée ([`RebuildDialog::finish`]).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_api::{Event, WaitReason};

use crate::ansi::clean_log_line;
use crate::error_dialog::report_text;
use crate::outcome::{ApplyEnd, EndKind};
use crate::time::local_hm;

/// Nombre maximal de lignes gardées dans le journal affiché (les plus anciennes
/// sont retirées) : une reconstruction peut produire des dizaines de milliers
/// de lignes.
pub const MAX_LOG_LINES: usize = 5000;

/// Libellé traduit d'une étape du helper (`docs/protocol/events.md`) ;
/// `fallback` (anglais) pour un identifiant inconnu.
pub fn step_label(id: &str, fallback: &str) -> String {
    match id {
        "validate" => gettext("Checking the changes"),
        "pre_evaluate" => gettext("Evaluating the new configuration"),
        "wait_update" => gettext("Waiting for the GLF OS update to finish"),
        "write" => gettext("Writing the configuration files"),
        "stage" => gettext("Preparing files"),
        "rebuild" => gettext("Rebuilding the system, this may take a few minutes"),
        "actions" => gettext("Running the requested actions"),
        "restore" => gettext("Restoring the previous files"),
        _ => fallback.to_owned(),
    }
}

/// Texte d'un événement `waiting` (§5.9).
pub fn waiting_text(reason: WaitReason, since: Option<u64>) -> String {
    let base = match reason {
        WaitReason::GlfUpdateRunning => {
            gettext("A GLF OS update is running: the changes will be applied when it finishes.")
        }
        WaitReason::GlfUpdateRetry => gettext(
            "A GLF OS update started at the same time: your files are kept and the rebuild will be retried when it finishes.",
        ),
    };
    match since {
        Some(secs) => format!(
            "{base} {}",
            gettext("Update running since {time}.").replace("{time}", &local_hm(secs))
        ),
        None => base,
    }
}

type Callback = Rc<RefCell<Option<Box<dyn Fn()>>>>;

/// Dialogue de reconstruction.
#[derive(Clone)]
pub struct RebuildDialog {
    dialog: adw::Dialog,
    spinner: adw::Spinner,
    status_icon: gtk::Image,
    status: gtk::Label,
    waiting: gtk::Label,
    message: gtk::Label,
    buffer: gtk::TextBuffer,
    view: gtk::TextView,
    log_lines: Rc<Cell<usize>>,
    close_button: gtk::Button,
    reboot_button: gtk::Button,
    reload_button: gtk::Button,
    retry_button: gtk::Button,
    copy_button: gtk::Button,
    running: Rc<Cell<bool>>,
    report: Rc<RefCell<String>>,
    on_reboot: Callback,
    on_reload: Callback,
    on_retry: Callback,
}

impl Default for RebuildDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl RebuildDialog {
    /// Dialogue dans l'état « en attente d'authentification ».
    pub fn new() -> Self {
        let dialog = adw::Dialog::builder()
            .title(gettext("Applying Changes"))
            .content_width(720)
            .content_height(520)
            .can_close(false)
            .build();
        let toolbar = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        toolbar.add_top_bar(&header);

        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();

        let status_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let spinner = adw::Spinner::new();
        let status_icon = gtk::Image::builder().visible(false).pixel_size(24).build();
        status_icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        let status = gtk::Label::builder()
            .label(gettext("Waiting for authentication…"))
            .xalign(0.0)
            .wrap(true)
            .hexpand(true)
            .css_classes(["heading"])
            .build();
        status.set_accessible_role(gtk::AccessibleRole::Status);
        status_box.append(&spinner);
        status_box.append(&status_icon);
        status_box.append(&status);
        body.append(&status_box);

        let waiting = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .visible(false)
            .css_classes(["dim-label"])
            .build();
        body.append(&waiting);

        let message = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .selectable(true)
            .visible(false)
            .build();
        body.append(&message);

        let buffer = gtk::TextBuffer::new(None);
        let view = gtk::TextView::builder()
            .buffer(&buffer)
            .editable(false)
            .cursor_visible(false)
            .monospace(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(6)
            .bottom_margin(6)
            .left_margin(6)
            .right_margin(6)
            .build();
        view.update_property(&[gtk::accessible::Property::Label(&gettext("Rebuild log"))]);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&view)
            .vexpand(true)
            .css_classes(["card"])
            .build();
        let log_expander = gtk::Expander::builder()
            .label(gettext("Show the log"))
            .child(&scrolled)
            .expanded(true)
            .vexpand(true)
            .build();
        body.append(&log_expander);

        let buttons = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .halign(gtk::Align::End)
            .build();
        let button = |label: &str, visible: bool| {
            gtk::Button::builder()
                .label(label)
                .use_underline(true)
                .visible(visible)
                .css_classes(["pill"])
                .build()
        };
        let copy_button = button(&gettext("_Copy Report"), false);
        let reload_button = button(&gettext("_Reload Panels"), false);
        let retry_button = button(&gettext("_Apply Again"), false);
        let reboot_button = button(&gettext("_Restart Now"), false);
        reboot_button.add_css_class("suggested-action");
        let close_button = button(&gettext("_Close"), true);
        close_button.set_sensitive(false);
        for b in [
            &copy_button,
            &reload_button,
            &retry_button,
            &close_button,
            &reboot_button,
        ] {
            buttons.append(b);
        }
        body.append(&buttons);
        toolbar.set_content(Some(&body));
        dialog.set_child(Some(&toolbar));

        let this = RebuildDialog {
            dialog,
            spinner,
            status_icon,
            status,
            waiting,
            message,
            buffer,
            view,
            log_lines: Rc::new(Cell::new(0)),
            close_button,
            reboot_button,
            reload_button,
            retry_button,
            copy_button,
            running: Rc::new(Cell::new(true)),
            report: Rc::new(RefCell::new(String::new())),
            on_reboot: Rc::new(RefCell::new(None)),
            on_reload: Rc::new(RefCell::new(None)),
            on_retry: Rc::new(RefCell::new(None)),
        };
        this.connect_buttons();
        this
    }

    fn connect_buttons(&self) {
        let dialog = self.dialog.clone();
        self.close_button.connect_clicked(move |_| {
            dialog.force_close();
        });
        let invoke = |button: &gtk::Button, callback: &Callback| {
            let dialog = self.dialog.clone();
            let callback = callback.clone();
            button.connect_clicked(move |_| {
                // Rappel avant la fermeture : `closed` arrive ensuite.
                if let Some(cb) = callback.borrow().as_ref() {
                    cb();
                }
                dialog.force_close();
            });
        };
        invoke(&self.reboot_button, &self.on_reboot);
        invoke(&self.reload_button, &self.on_reload);
        invoke(&self.retry_button, &self.on_retry);
        let report = self.report.clone();
        let copy = self.copy_button.clone();
        self.copy_button.connect_clicked(move |_| {
            copy.clipboard().set_text(&report.borrow());
        });
        // Fermeture refusée pendant l'exécution (Échap, bouton de la barre).
        let running = self.running.clone();
        let status = self.status.clone();
        self.dialog.connect_close_attempt(move |_| {
            if running.get() {
                status.error_bell();
            }
        });
    }

    /// Affiche le dialogue au-dessus de `parent`.
    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.dialog.present(Some(parent));
    }

    /// Vrai tant que le helper tourne.
    pub fn is_running(&self) -> bool {
        self.running.get()
    }

    /// Appelé quand l'utilisateur choisit « Redémarrer maintenant ».
    pub fn connect_reboot(&self, callback: impl Fn() + 'static) {
        *self.on_reboot.borrow_mut() = Some(Box::new(callback));
    }

    /// Appelé quand l'utilisateur choisit « Recharger les panneaux » (conflit).
    pub fn connect_reload(&self, callback: impl Fn() + 'static) {
        *self.on_reload.borrow_mut() = Some(Box::new(callback));
    }

    /// Appelé quand l'utilisateur choisit « Appliquer de nouveau ».
    pub fn connect_retry(&self, callback: impl Fn() + 'static) {
        *self.on_retry.borrow_mut() = Some(Box::new(callback));
    }

    /// Appelé à la fermeture du dialogue.
    pub fn connect_closed(&self, callback: impl Fn() + 'static) {
        self.dialog.connect_closed(move |_| callback());
    }

    /// Change la ligne d'état (ex. « Vérifications… »).
    pub fn set_status(&self, text: &str) {
        self.status.set_label(&crate::text::gtk_text(text));
    }

    /// Ajoute une ligne au journal (nettoyée des séquences ANSI).
    pub fn append_log(&self, line: &str) {
        let line = clean_log_line(line);
        let mut end = self.buffer.end_iter();
        self.buffer.insert(&mut end, &line);
        self.buffer.insert(&mut end, "\n");
        let count = self.log_lines.get() + 1;
        if count > MAX_LOG_LINES {
            let mut start = self.buffer.start_iter();
            let mut second = self
                .buffer
                .iter_at_line(1)
                .unwrap_or(self.buffer.end_iter());
            self.buffer.delete(&mut start, &mut second);
        } else {
            self.log_lines.set(count);
        }
        let mark = self
            .buffer
            .create_mark(None, &self.buffer.end_iter(), false);
        self.view.scroll_mark_onscreen(&mark);
        self.buffer.delete_mark(&mark);
    }

    /// Intègre un événement du helper.
    pub fn push_event(&self, event: &Event) {
        match event {
            Event::Step { id, label } => {
                self.waiting.set_visible(false);
                let text = step_label(id, label);
                self.status.set_label(&crate::text::gtk_text(&text));
                self.append_log(&format!("==> {text}"));
            }
            Event::Log { line, .. } => self.append_log(line),
            Event::Waiting {
                reason,
                since,
                detail,
            } => {
                let text = waiting_text(*reason, *since);
                self.waiting.set_label(&crate::text::gtk_text(&text));
                self.waiting.set_visible(true);
                self.status
                    .set_label(&gettext("Waiting for the GLF OS update to finish"));
                if let Some(detail) = detail {
                    self.append_log(detail);
                }
            }
            Event::Warning { message, .. } => {
                self.append_log(&format!("{}: {message}", gettext("Warning")));
            }
            Event::Result {
                status,
                reason,
                message,
                ..
            } => {
                // Le message du helper (en anglais) reste visible dans le journal.
                let mut line = format!("==> result: {status:?}");
                if let Some(reason) = reason {
                    line.push_str(&format!(" ({reason})"));
                }
                if let Some(message) = message {
                    line.push_str(&format!(": {message}"));
                }
                self.append_log(&line);
            }
        }
    }

    /// Termine : arrête l'animation, affiche l'écran de fin et les boutons
    /// utiles. Une authentification annulée ferme le dialogue sans message (§5.5).
    pub fn finish(&self, end: &ApplyEnd) {
        self.running.set(false);
        self.dialog.set_can_close(true);
        self.spinner.set_visible(false);
        self.waiting.set_visible(false);
        if end.kind == EndKind::Cancelled {
            self.dialog.force_close();
            return;
        }
        let (icon, class) = match end.kind {
            EndKind::Success => ("object-select-symbolic", "success"),
            EndKind::SuccessWithWarnings => ("dialog-warning-symbolic", "warning"),
            EndKind::Failure | EndKind::Cancelled => ("dialog-error-symbolic", "error"),
        };
        self.status_icon.set_icon_name(Some(icon));
        self.status_icon.add_css_class(class);
        self.status_icon.set_visible(true);
        self.status.set_label(&crate::text::gtk_text(&end.title));
        self.message.set_label(&crate::text::gtk_text(&end.message));
        self.message.set_visible(true);
        self.close_button.set_sensitive(true);
        if end.offer_reboot {
            self.close_button.set_label(&gettext("_Later"));
            self.reboot_button.set_visible(true);
            self.reboot_button.grab_focus();
        } else {
            self.close_button.add_css_class("suggested-action");
            self.close_button.grab_focus();
        }
        self.reload_button.set_visible(end.offer_reload);
        self.retry_button.set_visible(end.offer_retry);
        if end.kind != EndKind::Success {
            let log = self
                .buffer
                .text(&self.buffer.start_iter(), &self.buffer.end_iter(), false);
            let tail: Vec<&str> = log.lines().rev().take(80).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            let detail = format!(
                "{}\n{}\n\n{}",
                end.message,
                end.detail.as_deref().unwrap_or(""),
                tail.join("\n")
            );
            *self.report.borrow_mut() =
                crate::text::gtk_text(&report_text(&end.title, &detail)).into_owned();
            self.copy_button.set_visible(true);
        }
    }
}
