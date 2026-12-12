//! Page de la fonctionnalité `{{feature}}` (§4.8).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_{{ident}}::Backend;
use glfos_panel_view::ViewContext;

use crate::FeatureGroup;

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("{{feature_title}}"))
        .build();
    let enabled = adw::SwitchRow::builder()
        .title(gettext("Enable {{feature_title}}"))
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
                .{{feature}}
                .set_enabled(row.is_active());
            services.pending_changed();
        });
    }
    Box::new({{Feature}}Group {
        backend: Rc::clone(backend),
        group,
        enabled,
        updating,
    })
}

struct {{Feature}}Group {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    enabled: adw::SwitchRow,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Rc<Cell<bool>>,
}

impl FeatureGroup for {{Feature}}Group {
    fn widget(&self) -> adw::PreferencesGroup {
        self.group.clone()
    }

    fn refresh(&self) {
        let backend = self.backend.borrow();
        let settings = backend.features().{{feature}}.settings();
        self.updating.set(true);
        self.enabled.set_sensitive(settings.is_some());
        if let Some(settings) = settings {
            self.enabled.set_active(settings.enabled);
        }
        self.updating.set(false);
    }
}
