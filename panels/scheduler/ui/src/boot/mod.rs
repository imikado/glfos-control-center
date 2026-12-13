//! Page de la fonctionnalité `boot` (§4.8) : « Turn back on at startup ».
//! Réglage immédiat : l'action `SetBootScheduler` / `ClearBootScheduler` du
//! helper est lancée au clic (authentification polkit), sans passer par la
//! barre des modifications en attente.

use std::cell::Cell;
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gettextrs::gettext;
use glfos_ui_kit::marks;

use crate::hub::{FeatureGroup, Hub};

/// Construit le groupe de la fonctionnalité.
pub(crate) fn group(hub: &Rc<Hub>) -> Rc<dyn FeatureGroup> {
    let row = adw::SwitchRow::builder()
        .title(gettext("Turn back on at startup"))
        .subtitle(gettext("Keeps this choice after a restart"))
        .build();
    row.add_suffix(&marks::immediate_tag());
    let group = adw::PreferencesGroup::new();
    group.add(&row);

    let page = Rc::new(BootGroup {
        hub: Rc::downgrade(hub),
        group,
        row: row.clone(),
        syncing: Cell::new(false),
    });
    {
        let page = Rc::clone(&page);
        row.connect_active_notify(move |row| {
            if page.syncing.get() {
                return;
            }
            if let Some(hub) = page.hub.upgrade() {
                hub.set_boot(row.is_active());
            }
        });
    }
    page
}

struct BootGroup {
    hub: Weak<Hub>,
    group: adw::PreferencesGroup,
    row: adw::SwitchRow,
    syncing: Cell<bool>,
}

impl FeatureGroup for BootGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {
        let Some(hub) = self.hub.upgrade() else {
            return;
        };
        let backend = hub.backend.borrow();
        let active = backend.live().model().active();
        self.syncing.set(true);
        self.row.set_active(backend.boot().choice().is_some());
        // Comme glf-scx : on n'enregistre un choix que si un ordonnanceur tourne.
        self.row
            .set_sensitive(backend.is_operational() && active && !hub.is_busy());
        if backend.boot().is_foreign() {
            self.row.set_subtitle(&gettext(
                "Another startup configuration exists; saving a choice replaces it",
            ));
        } else {
            self.row
                .set_subtitle(&gettext("Keeps this choice after a restart"));
        }
        self.syncing.set(false);
    }
}
