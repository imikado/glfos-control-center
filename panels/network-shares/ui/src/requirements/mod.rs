//! Page de la fonctionnalité `requirements` (§4.8) : prérequis du client
//! CIFS et avertissements du panneau (identifiants sous `/etc/nixos`…).
//! La correction est automatique : les prérequis sont écrits avec les
//! modifications en attente.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_api::PanelBackend;
use glfos_panel_network_shares::Backend;
use glfos_ui_kit::issues::issue_row;

use crate::FeatureGroup;

/// Groupe des problèmes du panneau.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Requirements and warnings"))
        .visible(false)
        .build();
    Box::new(RequirementsGroup {
        backend: Rc::clone(backend),
        group,
        rows: RefCell::new(Vec::new()),
    })
}

struct RequirementsGroup {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<gtk::Widget>>,
}

impl FeatureGroup for RequirementsGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {
        for row in self.rows.borrow_mut().drain(..) {
            self.group.remove(&row);
        }
        let issues = self.backend.borrow().health();
        self.group.set_visible(!issues.is_empty());
        for issue in &issues {
            let row = issue_row(issue);
            self.group.add(&row);
            self.rows.borrow_mut().push(row);
        }
    }
}
