//! Page de la fonctionnalité `channel` (§4.8) : canal GLF OS.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_customization::Backend;
use glfos_panel_view::ViewContext;

use crate::FeatureGroup;

/// Libellé d'un canal (msgids littéraux, extraits par `xtask i18n`).
fn channel_label(name: &str) -> String {
    match name {
        "main" => gettext("Stable (main)"),
        "testing" => gettext("Testing"),
        other => other.to_owned(),
    }
}

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Channel"))
        .description(gettext(
            "The testing channel receives changes earlier and can be less stable. A change takes effect after a restart.",
        ))
        .build();
    let row = adw::ComboRow::builder()
        .title(gettext("GLF OS channel"))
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
            let names = backend.borrow().features().channel.choice().names();
            if let Some(name) = names.get(row.selected() as usize) {
                if backend.borrow_mut().features_mut().channel.select(name) {
                    services.pending_changed();
                }
            }
        });
    }
    Box::new(ChannelGroup {
        backend: Rc::clone(backend),
        group,
        row,
        updating,
    })
}

struct ChannelGroup {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    row: adw::ComboRow,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Rc<Cell<bool>>,
}

impl FeatureGroup for ChannelGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {
        let backend = self.backend.borrow();
        let choice = backend.features().channel.choice();
        let names = choice.names();
        let labels: Vec<String> = names.iter().map(|n| channel_label(n)).collect();
        self.updating.set(true);
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.row.set_model(Some(&gtk::StringList::new(&refs)));
        match choice
            .current()
            .and_then(|c| names.iter().position(|n| *n == c))
        {
            Some(index) => {
                self.row.set_selected(u32::try_from(index).unwrap_or(0));
                self.row.set_subtitle("");
            }
            None => {
                // Canal non géré (develop…) : ni choisi ni deviné.
                self.row.set_selected(gtk::INVALID_LIST_POSITION);
                self.row.set_subtitle(&gettext(
                    "The channel of this system is not main or testing",
                ));
            }
        }
        // Un flake de schéma inconnu ne se modifie pas.
        self.row
            .set_sensitive(choice.available() && choice.loaded().is_some());
        self.updating.set(false);
    }
}
