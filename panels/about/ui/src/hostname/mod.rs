//! Page de la fonctionnalité `hostname` (§4.8) : nom de la machine, validé
//! en direct avec le motif publié par le catalogue.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_about::Backend;
use glfos_panel_view::ViewContext;
use glfos_ui_kit::form::ValidatedEntryRow;

use crate::FeatureGroup;

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Computer name"))
        .description(gettext(
            "The name this computer has on the network. It is saved in customized.nix; configuration.nix is not changed.",
        ))
        .build();
    let entry = {
        let backend = Rc::clone(backend);
        ValidatedEntryRow::new(&gettext("Computer name"), move |text| {
            match backend.borrow().features().hostname.choice().check(text) {
                None => Ok(()),
                Some(problem) => Err(gettext(problem.message())),
            }
        })
    };
    group.add(entry.widget());
    let locked = adw::ActionRow::builder()
        .title(gettext("The computer name cannot be changed"))
        .visible(false)
        .build();
    group.add(&locked);

    let updating = Rc::new(Cell::new(false));
    {
        let backend = Rc::clone(backend);
        let updating = Rc::clone(&updating);
        let services = Rc::clone(&ctx.services);
        entry.connect_changed(move |text, _valid| {
            if updating.get() {
                return;
            }
            backend.borrow_mut().features_mut().hostname.set(text);
            services.pending_changed();
        });
    }
    {
        // Saisie abandonnée : la dernière valeur valide reste.
        let backend = Rc::clone(backend);
        entry.row().connect_unmap(move |_| {
            backend
                .borrow_mut()
                .features_mut()
                .hostname
                .forget_invalid();
        });
    }
    Box::new(HostnameGroup {
        backend: Rc::clone(backend),
        group,
        entry,
        locked,
        updating,
    })
}

struct HostnameGroup {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    entry: ValidatedEntryRow,
    locked: adw::ActionRow,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Rc<Cell<bool>>,
}

impl FeatureGroup for HostnameGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {
        let backend = self.backend.borrow();
        let choice = backend.features().hostname.choice();
        self.updating.set(true);
        // Un saisie invalide en cours reste affichée : seule une valeur
        // acceptée est renvoyée par `shown()`.
        if choice.problem().is_none() {
            self.entry
                .set_text(&glfos_ui_kit::gtk_text(choice.shown().unwrap_or_default()));
        }
        self.entry.row().set_sensitive(choice.is_editable());
        let reason = choice.locked_reason().map(str::to_owned).or_else(|| {
            (!choice.is_editable() && backend.is_ready())
                .then(|| "The computer name is not published by this version of GLF OS".to_owned())
        });
        match reason {
            Some(reason) => {
                self.locked
                    .set_subtitle(&glfos_ui_kit::gtk_text(&gettext(&reason)));
                self.locked.set_visible(true);
            }
            None => self.locked.set_visible(false),
        }
        self.updating.set(false);
    }
}
