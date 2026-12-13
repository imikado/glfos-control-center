//! Page de la fonctionnalité `message`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_api::PanelBackend;
use glfos_panel_demo::message::domain::validate_message;
use glfos_panel_demo::Backend;
use glfos_panel_view::{PanelView, ViewContext};

struct Widgets {
    enabled: adw::SwitchRow,
    message: adw::EntryRow,
}

/// Vue du panneau de démonstration.
pub struct DemoView {
    backend: Rc<RefCell<Backend>>,
    widgets: Rc<RefCell<Option<Widgets>>>,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Rc<Cell<bool>>,
}

impl DemoView {
    pub fn new(backend: Rc<RefCell<Backend>>) -> Self {
        DemoView {
            backend,
            widgets: Rc::new(RefCell::new(None)),
            updating: Rc::new(Cell::new(false)),
        }
    }
}

impl PanelView for DemoView {
    fn build(&self, ctx: &ViewContext) -> gtk::Widget {
        let page = adw::PreferencesPage::new();
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Demo"))
            .description(gettext(
                "Example panel: writes /etc/glfos-demo.txt through the shared pipeline",
            ))
            .build();
        let enabled = adw::SwitchRow::builder()
            .title(gettext("Write the demo file"))
            .build();
        let message = adw::EntryRow::builder().title(gettext("Message")).build();
        group.add(&enabled);
        group.add(&message);
        page.add(&group);

        {
            let backend = self.backend.clone();
            let updating = self.updating.clone();
            let services = ctx.services.clone();
            enabled.connect_active_notify(move |row| {
                if updating.get() {
                    return;
                }
                backend.borrow_mut().set_enabled(row.is_active());
                services.pending_changed();
            });
        }
        {
            let backend = self.backend.clone();
            let updating = self.updating.clone();
            let services = ctx.services.clone();
            message.connect_changed(move |row| {
                if updating.get() {
                    return;
                }
                let text = row.text().to_string();
                // Validation en direct (§7) : style d'erreur sur la ligne.
                if validate_message(&text).is_ok() {
                    row.remove_css_class("error");
                } else {
                    row.add_css_class("error");
                }
                backend.borrow_mut().set_message(text);
                services.pending_changed();
            });
        }

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&page);
        *self.widgets.borrow_mut() = Some(Widgets { enabled, message });
        self.refresh();
        content.upcast()
    }

    fn refresh(&self) {
        let widgets = self.widgets.borrow();
        let Some(w) = widgets.as_ref() else {
            return;
        };
        let backend = self.backend.borrow();
        self.updating.set(true);
        // Les problèmes de `Degraded` sont affichés par la fenêtre (une seule fois).
        let settings = backend.settings();
        w.enabled.set_sensitive(settings.is_some());
        w.message.set_sensitive(settings.is_some());
        if let Some(settings) = settings {
            w.enabled.set_active(settings.enabled);
            if w.message.text() != settings.message {
                w.message.set_text(&settings.message);
            }
        }
        self.updating.set(false);
    }
}
