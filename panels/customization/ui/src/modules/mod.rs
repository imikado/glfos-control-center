//! Page de la fonctionnalité `modules` (§4.8) : groupes et applications.
//!
//! Un groupe est une ligne dépliable avec son interrupteur ; chaque
//! application a le sien. Un groupe est actif quand au moins une de ses
//! applications l'est.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::{dgettext, gettext};
use glfos_customized::catalog::{Catalog, Label, CATALOG_DOMAIN};
use glfos_panel_customization::Backend;
use glfos_panel_view::ViewContext;

use crate::FeatureGroup;

/// Libellé d'un catalogue : le msgid est traduit dans le domaine de glf-os ;
/// l'ancien format porte les deux langues.
pub(crate) fn label_text(label: &Label) -> String {
    match label {
        Label::Msgid(msgid) => dgettext(CATALOG_DOMAIN, msgid.as_str()),
        Label::Legacy { .. } => {
            let french = gtk::glib::language_names()
                .first()
                .is_some_and(|l| l.starts_with("fr"));
            label
                .legacy_text(french)
                .map_or_else(|| label.msgid().to_owned(), str::to_owned)
        }
    }
}

struct GroupRow {
    id: String,
    expander: adw::ExpanderRow,
    switch: gtk::Switch,
    apps: Vec<(String, adw::SwitchRow)>,
}

struct Inner {
    backend: Rc<RefCell<Backend>>,
    ctx: ViewContext,
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<GroupRow>>,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Cell<bool>,
    built: Cell<bool>,
}

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Applications"))
        .description(gettext(
            "Choose which groups of applications are installed.",
        ))
        .build();
    Box::new(ModulesGroup {
        inner: Rc::new(Inner {
            backend: Rc::clone(backend),
            ctx: ctx.clone(),
            group,
            rows: RefCell::new(Vec::new()),
            updating: Cell::new(false),
            built: Cell::new(false),
        }),
    })
}

struct ModulesGroup {
    inner: Rc<Inner>,
}

impl Inner {
    /// Crée les lignes d'après le catalogue (une fois : le catalogue ne
    /// change pas tant que le panneau est ouvert).
    fn build_rows(self: &Rc<Self>, catalog: &Catalog) {
        for (group_id, group) in &catalog.groups {
            let expander = adw::ExpanderRow::builder()
                .title(gtk::glib::markup_escape_text(&label_text(&group.label)).as_str())
                .build();
            if let Some(description) = &group.description {
                expander.set_subtitle(&gtk::glib::markup_escape_text(&label_text(description)));
            }
            let switch = gtk::Switch::builder().valign(gtk::Align::Center).build();
            switch.update_property(&[gtk::accessible::Property::Label(&label_text(&group.label))]);
            expander.add_suffix(&switch);
            let mut apps = Vec::new();
            for (section, items) in group.apps_by_section() {
                if let Some(section) = section {
                    let heading = adw::ActionRow::builder()
                        .title(gtk::glib::markup_escape_text(&label_text(section)).as_str())
                        .activatable(false)
                        .css_classes(["heading"])
                        .build();
                    expander.add_row(&heading);
                }
                for (app_id, app) in items {
                    let row = adw::SwitchRow::builder()
                        .title(gtk::glib::markup_escape_text(&label_text(&app.label)).as_str())
                        .build();
                    let weak = Rc::downgrade(self);
                    let (g, a) = (group_id.clone(), app_id.clone());
                    row.connect_active_notify(move |row| {
                        if let Some(inner) = weak.upgrade() {
                            if inner.updating.get() {
                                return;
                            }
                            inner.backend.borrow_mut().features_mut().modules.set_app(
                                &g,
                                &a,
                                row.is_active(),
                            );
                            inner.ctx.services.pending_changed();
                            inner.refresh();
                        }
                    });
                    expander.add_row(&row);
                    apps.push((app_id.clone(), row));
                }
            }
            let weak = Rc::downgrade(self);
            let g = group_id.clone();
            switch.connect_active_notify(move |switch| {
                if let Some(inner) = weak.upgrade() {
                    if inner.updating.get() {
                        return;
                    }
                    inner
                        .backend
                        .borrow_mut()
                        .features_mut()
                        .modules
                        .set_group(&g, switch.is_active());
                    inner.ctx.services.pending_changed();
                    inner.refresh();
                }
            });
            self.group.add(&expander);
            self.rows.borrow_mut().push(GroupRow {
                id: group_id.clone(),
                expander,
                switch,
                apps,
            });
        }
    }

    fn refresh(self: &Rc<Self>) {
        let backend = self.backend.borrow();
        let set = backend.features().modules.set();
        let Some(catalog) = set.catalog() else {
            self.group.set_visible(false);
            return;
        };
        self.group.set_visible(true);
        if !self.built.replace(true) {
            self.build_rows(catalog);
        }
        self.updating.set(true);
        let rows = self.rows.borrow();
        let active_groups = rows.iter().filter(|r| set.group_enabled(&r.id)).count();
        for row in rows.iter() {
            let on = set.group_enabled(&row.id);
            row.switch.set_active(on);
            let total = row.apps.len();
            let active = row
                .apps
                .iter()
                .filter(|(app, _)| set.app_enabled(&row.id, app))
                .count();
            let counter = gettext("{active} of {total} enabled")
                .replace("{active}", &active.to_string())
                .replace("{total}", &total.to_string());
            let description = catalog
                .groups
                .get(&row.id)
                .and_then(|g| g.description.as_ref())
                .map(label_text);
            row.expander
                .set_subtitle(&gtk::glib::markup_escape_text(&match description {
                    Some(d) => format!("{d} — {counter}"),
                    None => counter,
                }));
            for (app, widget) in &row.apps {
                widget.set_active(set.app_enabled(&row.id, app));
            }
        }
        self.group.set_description(Some(
            &gettext("{active} of {total} groups enabled")
                .replace("{active}", &active_groups.to_string())
                .replace("{total}", &rows.len().to_string()),
        ));
        self.updating.set(false);
    }
}

impl FeatureGroup for ModulesGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.inner.group.clone()]
    }

    fn refresh(&self) {
        self.inner.refresh();
    }
}
