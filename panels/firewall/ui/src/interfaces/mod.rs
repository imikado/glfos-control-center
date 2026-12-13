//! Page de la fonctionnalité `interfaces` (§4.8) : interfaces réseau de
//! confiance (liste, ajout par saisie libre ou proposition, suppression).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_firewall::interfaces::domain::{validate_name, SUGGESTIONS};
use glfos_panel_firewall::Backend;
use glfos_panel_view::ViewContext;

use crate::FeatureGroup;

struct Inner {
    backend: Rc<RefCell<Backend>>,
    ctx: ViewContext,
    group: adw::PreferencesGroup,
    /// Ajout : propositions et saisie libre, sous la liste.
    add_group: adw::PreferencesGroup,
    entry: adw::EntryRow,
    /// Lignes de la liste, retirées puis recréées à chaque rafraîchissement.
    rows: RefCell<Vec<adw::ActionRow>>,
}

/// Libellés des propositions (msgids littéraux, extraits par `xtask i18n`).
fn suggestion_label(name: &str) -> String {
    match name {
        "docker0" => gettext("Docker"),
        "virbr0" => gettext("Libvirt / QEMU"),
        "br0" => gettext("Network bridge"),
        other => other.to_owned(),
    }
}

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Trusted interfaces"))
        .description(gettext("Traffic from these interfaces is never filtered"))
        .build();
    let entry = adw::EntryRow::builder()
        .title(gettext("Add an interface"))
        .show_apply_button(true)
        .build();
    let inner = Rc::new(Inner {
        backend: Rc::clone(backend),
        ctx: ctx.clone(),
        group,
        add_group: adw::PreferencesGroup::new(),
        entry,
        rows: RefCell::new(Vec::new()),
    });

    // Saisie libre : validation en direct, ajout à la validation de la ligne.
    {
        let weak = Rc::downgrade(&inner);
        inner.entry.connect_changed(move |row| {
            let text = row.text();
            if text.is_empty() || validate_name(text.trim()).is_ok() {
                row.remove_css_class("error");
            } else {
                row.add_css_class("error");
            }
        });
        inner.entry.connect_apply(move |row| {
            if let Some(inner) = weak.upgrade() {
                let name = row.text().to_string();
                if inner.add(&name) {
                    row.set_text("");
                    row.remove_css_class("error");
                } else {
                    row.add_css_class("error");
                }
            }
        });
    }

    // Propositions.
    let suggestions = adw::ActionRow::builder()
        .title(gettext("Suggestions"))
        .build();
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_valign(gtk::Align::Center);
    for (name, _) in SUGGESTIONS {
        let button = gtk::Button::with_label(name);
        button.add_css_class("flat");
        button.set_tooltip_text(Some(&suggestion_label(name)));
        let weak = Rc::downgrade(&inner);
        button.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                inner.add(name);
            }
        });
        buttons.append(&button);
    }
    suggestions.add_suffix(&buttons);
    inner.add_group.add(&suggestions);
    inner.add_group.add(&inner.entry);
    Box::new(InterfacesGroup { inner })
}

impl Inner {
    /// Ajoute une interface ; vrai si elle l'est (message d'erreur sinon).
    fn add(self: &Rc<Self>, name: &str) -> bool {
        let result = self
            .backend
            .borrow_mut()
            .features_mut()
            .interfaces
            .add(name);
        match result {
            Ok(()) => {
                self.ctx.services.pending_changed();
                self.refresh();
                true
            }
            Err(error) => {
                self.ctx.services.toast(&gettext(&error.message));
                false
            }
        }
    }

    fn remove(self: &Rc<Self>, name: &str) {
        self.backend
            .borrow_mut()
            .features_mut()
            .interfaces
            .remove(name);
        self.ctx.services.pending_changed();
        self.refresh();
    }

    fn row(self: &Rc<Self>, name: &str) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(name)
            .use_markup(false)
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("network-wired-symbolic"));
        let button = gtk::Button::from_icon_name("user-trash-symbolic");
        button.add_css_class("flat");
        button.set_valign(gtk::Align::Center);
        let label = gettext("Remove the interface");
        button.set_tooltip_text(Some(&label));
        button.update_property(&[gtk::accessible::Property::Label(&label)]);
        let weak: Weak<Inner> = Rc::downgrade(self);
        let name = name.to_owned();
        button.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                inner.remove(&name);
            }
        });
        row.add_suffix(&button);
        row
    }

    fn refresh(self: &Rc<Self>) {
        for row in self.rows.borrow_mut().drain(..) {
            self.group.remove(&row);
        }
        let backend = self.backend.borrow();
        let loaded = backend.features().interfaces.settings().is_some();
        self.group.set_sensitive(loaded);
        self.add_group.set_sensitive(loaded);
        if !loaded {
            return;
        }
        let mut rows = Vec::new();
        let trusted = backend.features().interfaces.trusted();
        if trusted.is_empty() {
            let row = adw::ActionRow::builder()
                .title(gettext("No trusted interface"))
                .sensitive(false)
                .build();
            self.group.add(&row);
            rows.push(row);
        }
        for name in trusted {
            let row = self.row(name);
            self.group.add(&row);
            rows.push(row);
        }
        *self.rows.borrow_mut() = rows;
    }
}

struct InterfacesGroup {
    inner: Rc<Inner>,
}

impl FeatureGroup for InterfacesGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.inner.group.clone(), self.inner.add_group.clone()]
    }

    fn refresh(&self) {
        self.inner.refresh();
    }
}
