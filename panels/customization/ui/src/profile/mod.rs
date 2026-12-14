//! Page de la fonctionnalité `profile` (§4.8) : choix du profil.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_customization::Backend;
use glfos_panel_view::ViewContext;

use crate::{FeatureGroup, RefreshAll};

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(
    backend: &Rc<RefCell<Backend>>,
    ctx: &ViewContext,
    refresh_all: &RefreshAll,
) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Edition"))
        .description(gettext(
            "A profile is a set of applications. Choosing another one starts again from its presets.",
        ))
        .build();
    let row = adw::ComboRow::builder()
        .title(gettext("Profile"))
        .use_markup(false)
        .model(&gtk::StringList::new(&[]))
        .build();
    group.add(&row);

    let updating = Rc::new(Cell::new(false));
    {
        let backend = Rc::clone(backend);
        let updating = Rc::clone(&updating);
        let services = Rc::clone(&ctx.services);
        let refresh_all = Rc::clone(refresh_all);
        row.connect_selected_notify(move |row| {
            if updating.get() {
                return;
            }
            let names = backend.borrow().features().profile.choice().names();
            if let Some(name) = names.get(row.selected() as usize) {
                if backend.borrow_mut().set_profile(name) {
                    services.pending_changed();
                    refresh_all();
                }
            }
        });
    }
    Box::new(ProfileGroup {
        backend: Rc::clone(backend),
        group,
        row,
        updating,
    })
}

struct ProfileGroup {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    row: adw::ComboRow,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Rc<Cell<bool>>,
}

impl FeatureGroup for ProfileGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {
        let backend = self.backend.borrow();
        let choice = backend.features().profile.choice();
        let names = choice.names();
        self.updating.set(true);
        let labels: Vec<&str> = names.iter().map(String::as_str).collect();
        self.row.set_model(Some(&gtk::StringList::new(&labels)));
        if let Some(index) = names.iter().position(|n| n == choice.current()) {
            self.row.set_selected(u32::try_from(index).unwrap_or(0));
        }
        self.group.set_visible(!names.is_empty());
        self.updating.set(false);
    }
}
