//! Page de la fonctionnalité `advanced` (§4.8) : mode avancé.
//!
//! La case « Advanced mode » apparaît seulement si glf-os publie
//! `advanced.json`. Cochée, elle montre un groupe par type d'activation (à la
//! prochaine mise à jour automatique, au prochain démarrage) avec une liste
//! déroulante par réglage `enum`. Le nom de la machine et les comptes sont
//! dans les panneaux À propos et Utilisateurs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::{dgettext, gettext};
use glfos_customized::advanced::{Activation, ADVANCED_DOMAIN};
use glfos_panel_customization::Backend;
use glfos_panel_view::ViewContext;

use crate::{FeatureGroup, RefreshAll};

struct Setting {
    id: String,
    choices: Vec<String>,
    row: adw::ComboRow,
}

struct Inner {
    backend: Rc<RefCell<Backend>>,
    ctx: ViewContext,
    refresh_all: RefreshAll,
    gate_group: adw::PreferencesGroup,
    gate: adw::SwitchRow,
    available: adw::PreferencesGroup,
    at_startup: adw::PreferencesGroup,
    settings: RefCell<Vec<Setting>>,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Cell<bool>,
    built: Cell<bool>,
}

/// Construit les groupes de lignes de la fonctionnalité.
pub(crate) fn group(
    backend: &Rc<RefCell<Backend>>,
    ctx: &ViewContext,
    refresh_all: &RefreshAll,
) -> Box<dyn FeatureGroup> {
    let gate_group = adw::PreferencesGroup::builder()
        .title(gettext("Advanced mode"))
        .description(gettext(
            "Settings for advanced users. They can change or disappear in a later version of GLF OS.",
        ))
        .visible(false)
        .build();
    let gate = adw::SwitchRow::builder()
        .title(gettext("Advanced mode"))
        .build();
    gate_group.add(&gate);
    let inner = Rc::new(Inner {
        backend: Rc::clone(backend),
        ctx: ctx.clone(),
        refresh_all: Rc::clone(refresh_all),
        gate_group,
        gate,
        available: adw::PreferencesGroup::builder()
            .title(gettext("Advanced options"))
            .description(gettext("Changes apply to the next automatic update."))
            .visible(false)
            .build(),
        at_startup: adw::PreferencesGroup::builder()
            .description(gettext("Changes apply at the next startup."))
            .visible(false)
            .build(),
        settings: RefCell::new(Vec::new()),
        updating: Cell::new(false),
        built: Cell::new(false),
    });
    let weak = Rc::downgrade(&inner);
    inner.gate.connect_active_notify(move |row| {
        if let Some(inner) = weak.upgrade() {
            if !inner.updating.get() {
                inner.toggled(row.is_active());
            }
        }
    });
    Box::new(AdvancedGroup { inner })
}

struct AdvancedGroup {
    inner: Rc<Inner>,
}

impl Inner {
    /// Premier changement de la case (jamais appliquée) ou mise en sommeil
    /// d'un mode actif sur la machine : on demande confirmation, comme
    /// glf-customizer.
    fn toggled(self: &Rc<Self>, on: bool) {
        let ask = {
            let backend = self.backend.borrow();
            let applied = backend.features().advanced.choices().loaded().mode;
            if on {
                applied.is_none()
            } else {
                applied == Some(true)
            }
        };
        if !ask {
            self.commit(on);
            return;
        }
        let (heading, body, action) = if on {
            (
                gettext("Enable advanced mode?"),
                gettext("Advanced options appear. Their settings only take effect after Apply. To undo, turn Advanced mode off and apply: the default values come back."),
                gettext("Enable"),
            )
        } else {
            (
                gettext("Disable advanced mode?"),
                gettext("After Apply, the advanced options return to their default values. Your choices are kept and come back if you enable advanced mode again."),
                gettext("Disable"),
            )
        };
        let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
        dialog.add_response("cancel", &gettext("Cancel"));
        dialog.add_response("confirm", &action);
        dialog.set_response_appearance("confirm", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("confirm"));
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if let Some(inner) = weak.upgrade() {
                if response == "confirm" {
                    inner.commit(on);
                } else {
                    // Annulé : la case revient à l'état du backend.
                    inner.refresh();
                }
            }
        });
        dialog.present(Some(&self.gate_group));
    }

    fn commit(self: &Rc<Self>, on: bool) {
        self.backend
            .borrow_mut()
            .features_mut()
            .advanced
            .set_mode(on);
        self.ctx.services.pending_changed();
        (self.refresh_all)();
    }

    /// Crée une ligne par réglage `enum` (une fois).
    fn build_rows(self: &Rc<Self>) {
        let backend = self.backend.borrow();
        let Some(catalog) = backend.features().advanced.choices().catalog() else {
            return;
        };
        let mut settings = Vec::new();
        for entry in &catalog.entries {
            let Some(setting) = entry.setting() else {
                continue;
            };
            let labels: Vec<String> = setting
                .choices
                .iter()
                .map(|c| dgettext(ADVANCED_DOMAIN, c.label()))
                .collect();
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let row = adw::ComboRow::builder()
                .title(
                    gtk::glib::markup_escape_text(&dgettext(ADVANCED_DOMAIN, entry.label()))
                        .as_str(),
                )
                .model(&gtk::StringList::new(&refs))
                .build();
            if let Some(description) = entry.description() {
                row.set_subtitle(&gtk::glib::markup_escape_text(&dgettext(
                    ADVANCED_DOMAIN,
                    description,
                )));
            }
            let ids: Vec<String> = setting.choices.iter().map(|c| c.id.clone()).collect();
            let weak = Rc::downgrade(self);
            let id = entry.id.clone();
            let ids_for_signal = ids.clone();
            row.connect_selected_notify(move |row| {
                if let Some(inner) = weak.upgrade() {
                    if inner.updating.get() {
                        return;
                    }
                    if let Some(choice) = ids_for_signal.get(row.selected() as usize) {
                        inner
                            .backend
                            .borrow_mut()
                            .features_mut()
                            .advanced
                            .set_value(&id, choice);
                        inner.ctx.services.pending_changed();
                    }
                }
            });
            if setting.activation == Activation::Boot {
                self.at_startup.add(&row);
            } else {
                self.available.add(&row);
            }
            settings.push(Setting {
                id: entry.id.clone(),
                choices: ids,
                row,
            });
        }
        *self.settings.borrow_mut() = settings;
    }

    fn refresh(self: &Rc<Self>) {
        let has_catalog = self
            .backend
            .borrow()
            .features()
            .advanced
            .choices()
            .available();
        self.gate_group.set_visible(has_catalog);
        if !has_catalog {
            self.available.set_visible(false);
            self.at_startup.set_visible(false);
            return;
        }
        if !self.built.replace(true) {
            self.build_rows();
        }
        self.updating.set(true);
        let backend = self.backend.borrow();
        let choices = backend.features().advanced.choices();
        let on = choices.mode() == Some(true);
        self.gate.set_active(on);
        let settings = self.settings.borrow();
        for setting in settings.iter() {
            if let Some(current) = choices.choice(&setting.id) {
                if let Some(index) = setting.choices.iter().position(|c| c == current) {
                    setting.row.set_selected(u32::try_from(index).unwrap_or(0));
                }
            }
        }
        // Un groupe n'apparaît que s'il a des réglages.
        let has = |activation: Activation| {
            choices.catalog().is_some_and(|c| {
                c.available()
                    .any(|(_, setting)| setting.activation == activation)
            })
        };
        self.available.set_visible(on && has(Activation::Switch));
        self.at_startup.set_visible(on && has(Activation::Boot));
        self.updating.set(false);
    }
}

impl FeatureGroup for AdvancedGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        let i = &self.inner;
        vec![
            i.gate_group.clone(),
            i.available.clone(),
            i.at_startup.clone(),
        ]
    }

    fn refresh(&self) {
        self.inner.refresh();
    }
}
