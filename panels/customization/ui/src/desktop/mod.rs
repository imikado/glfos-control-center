//! Page de la fonctionnalité `desktop` (§4.8) : choix du bureau.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::{dgettext, gettext};
use glfos_customized::catalog::CATALOG_DOMAIN;
use glfos_panel_customization::Backend;
use glfos_panel_view::ViewContext;

use crate::FeatureGroup;

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Desktop"))
        .description(gettext(
            "A new desktop cannot replace the one in use: it takes effect after a restart.",
        ))
        .build();
    let row = adw::ComboRow::builder()
        .title(gettext("Desktop environment"))
        .use_markup(false)
        .model(&gtk::StringList::new(&[]))
        .build();
    group.add(&row);

    let updating = Rc::new(Cell::new(false));
    {
        let backend = Rc::clone(backend);
        let updating = Rc::clone(&updating);
        let services = Rc::clone(&ctx.services);
        row.connect_selected_notify(move |row| {
            if updating.get() {
                return;
            }
            let names = backend.borrow().features().desktop.choice().names();
            if let Some(name) = names.get(row.selected() as usize) {
                if backend.borrow_mut().features_mut().desktop.select(name) {
                    services.pending_changed();
                }
            }
        });
    }
    Box::new(DesktopGroup {
        backend: Rc::clone(backend),
        group,
        row,
        updating,
    })
}

struct DesktopGroup {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    row: adw::ComboRow,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Rc<Cell<bool>>,
}

impl FeatureGroup for DesktopGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {
        let backend = self.backend.borrow();
        let choice = backend.features().desktop.choice();
        let names = choice.names();
        let labels: Vec<String> = names
            .iter()
            .map(|n| {
                choice
                    .label(n)
                    .map_or_else(|| n.clone(), |msgid| dgettext(CATALOG_DOMAIN, msgid))
            })
            .collect();
        self.updating.set(true);
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.row.set_model(Some(&gtk::StringList::new(&refs)));
        if let Some(index) = names.iter().position(|n| n == choice.current()) {
            self.row.set_selected(u32::try_from(index).unwrap_or(0));
        }
        // Un catalogue sans bureaux : rien à choisir.
        self.group.set_visible(!names.is_empty());
        self.updating.set(false);
    }
}
