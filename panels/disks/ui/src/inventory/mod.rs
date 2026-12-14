//! Page de la fonctionnalité `inventory` (§4.8).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_disks::Backend;
use glfos_panel_view::ViewContext;

use crate::FeatureGroup;

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Inventory"))
        .build();
    let enabled = adw::SwitchRow::builder()
        .title(gettext("Enable Inventory"))
        .build();
    group.add(&enabled);

    let updating = Rc::new(Cell::new(false));
    {
        let backend = Rc::clone(backend);
        let updating = Rc::clone(&updating);
        let services = Rc::clone(&ctx.services);
        enabled.connect_active_notify(move |row| {
            if updating.get() {
                return;
            }
            backend
                .borrow_mut()
                .features_mut()
                .inventory
                .set_enabled(row.is_active());
            services.pending_changed();
        });
    }
    Box::new(InventoryGroup {
        backend: Rc::clone(backend),
        group,
        enabled,
        updating,
    })
}

struct InventoryGroup {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    enabled: adw::SwitchRow,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Rc<Cell<bool>>,
}

impl FeatureGroup for InventoryGroup {
    fn widget(&self) -> adw::PreferencesGroup {
        self.group.clone()
    }

    fn refresh(&self) {
        let backend = self.backend.borrow();
        let settings = backend.features().inventory.settings();
        self.updating.set(true);
        self.enabled.set_sensitive(settings.is_some());
        if let Some(settings) = settings {
            self.enabled.set_active(settings.enabled);
        }
        self.updating.set(false);
    }
}
