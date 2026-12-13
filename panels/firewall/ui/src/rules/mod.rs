//! Page de la fonctionnalité `rules` (§4.8) : interrupteur du pare-feu et
//! liste des règles (ajout, modification, suppression, activation
//! individuelle). L'édition d'une règle est dans [`edit`].

mod edit;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_firewall::shared::Rule;
use glfos_panel_firewall::Backend;
use glfos_panel_view::ViewContext;

use crate::{FeatureGroup, RefreshAll};

pub(crate) struct Inner {
    pub(crate) backend: Rc<RefCell<Backend>>,
    pub(crate) ctx: ViewContext,
    protection: adw::PreferencesGroup,
    enable: adw::SwitchRow,
    list: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ActionRow>>,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Cell<bool>,
    refresh_all: RefreshAll,
}

/// Construit les groupes de lignes de la fonctionnalité.
pub(crate) fn group(
    backend: &Rc<RefCell<Backend>>,
    ctx: &ViewContext,
    refresh_all: &RefreshAll,
) -> Box<dyn FeatureGroup> {
    let protection = adw::PreferencesGroup::new();
    let enable = adw::SwitchRow::builder()
        .title(gettext("Enable NixOS firewall protection"))
        .subtitle(gettext("When off, no incoming connection is filtered"))
        .build();
    protection.add(&enable);

    let list = adw::PreferencesGroup::builder()
        .title(gettext("Rules"))
        .description(gettext("Ports opened to incoming connections"))
        .build();
    let add = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .tooltip_text(gettext("Add a rule"))
        .build();
    add.update_property(&[gtk::accessible::Property::Label(&gettext("Add a rule"))]);
    list.set_header_suffix(Some(&add));

    let inner = Rc::new(Inner {
        backend: Rc::clone(backend),
        ctx: ctx.clone(),
        protection,
        enable,
        list,
        rows: RefCell::new(Vec::new()),
        updating: Cell::new(false),
        refresh_all: Rc::clone(refresh_all),
    });
    {
        let weak = Rc::downgrade(&inner);
        inner.enable.connect_active_notify(move |row| {
            let Some(inner) = weak.upgrade() else { return };
            if inner.updating.get() {
                return;
            }
            inner
                .backend
                .borrow_mut()
                .features_mut()
                .rules
                .set_enabled(row.is_active());
            inner.ctx.services.pending_changed();
        });
    }
    {
        let weak = Rc::downgrade(&inner);
        add.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                edit::open(&inner, None);
            }
        });
    }
    Box::new(RulesGroup { inner })
}

impl Inner {
    /// Rafraîchit toutes les pages du panneau (après une modification).
    pub(crate) fn changed(&self) {
        self.ctx.services.pending_changed();
        (self.refresh_all)();
    }

    fn rule_row(self: &Rc<Self>, index: usize, rule: &Rule) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(&rule.name)
            .subtitle(format!(
                "{} {}",
                rule.protocol.label(),
                rule.ports.display()
            ))
            .use_markup(false)
            .activatable(true)
            .build();
        let switch = gtk::Switch::builder()
            .valign(gtk::Align::Center)
            .active(rule.enabled)
            .tooltip_text(gettext("Enable the rule"))
            .build();
        switch.update_property(&[gtk::accessible::Property::Label(&gettext(
            "Enable the rule",
        ))]);
        let weak: Weak<Inner> = Rc::downgrade(self);
        switch.connect_active_notify(move |switch| {
            let Some(inner) = weak.upgrade() else { return };
            if inner.updating.get() {
                return;
            }
            inner
                .backend
                .borrow_mut()
                .features_mut()
                .rules
                .set_rule_enabled(index, switch.is_active());
            inner.ctx.services.pending_changed();
        });
        row.add_suffix(&switch);

        let delete = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .tooltip_text(gettext("Delete the rule"))
            .build();
        delete.update_property(&[gtk::accessible::Property::Label(&gettext(
            "Delete the rule",
        ))]);
        let weak: Weak<Inner> = Rc::downgrade(self);
        delete.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                inner
                    .backend
                    .borrow_mut()
                    .features_mut()
                    .rules
                    .remove(index);
                inner.changed();
            }
        });
        row.add_suffix(&delete);
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));

        let weak: Weak<Inner> = Rc::downgrade(self);
        row.connect_activated(move |_| {
            if let Some(inner) = weak.upgrade() {
                edit::open(&inner, Some(index));
            }
        });
        row
    }

    fn refresh(self: &Rc<Self>) {
        for row in self.rows.borrow_mut().drain(..) {
            self.list.remove(&row);
        }
        let backend = self.backend.borrow();
        let settings = backend.features().rules.settings();
        self.updating.set(true);
        self.protection.set_sensitive(settings.is_some());
        self.list.set_sensitive(settings.is_some());
        let mut rows = Vec::new();
        if let Some(settings) = settings {
            self.enable.set_active(settings.enable);
            if settings.items.is_empty() {
                let row = adw::ActionRow::builder()
                    .title(gettext("No firewall rule configured"))
                    .sensitive(false)
                    .build();
                self.list.add(&row);
                rows.push(row);
            }
            for (index, rule) in settings.items.iter().enumerate() {
                let row = self.rule_row(index, rule);
                self.list.add(&row);
                rows.push(row);
            }
        }
        *self.rows.borrow_mut() = rows;
        self.updating.set(false);
    }
}

struct RulesGroup {
    inner: Rc<Inner>,
}

impl FeatureGroup for RulesGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.inner.protection.clone(), self.inner.list.clone()]
    }

    fn refresh(&self) {
        self.inner.refresh();
    }
}
