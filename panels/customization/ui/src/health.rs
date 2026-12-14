//! Remarques sans gravité du panneau (`health()`) : modifications à la main de
//! `customized.nix`, mode avancé masqué, flake de schéma inconnu. Affichées en
//! tête de page, avec la gravité en toutes lettres (§7).

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_api::PanelBackend;
use glfos_panel_customization::Backend;
use glfos_ui_kit::issues::issue_row;

use crate::FeatureGroup;

struct Health {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<gtk::Widget>>,
}

/// Groupe des remarques ; masqué quand il n'y en a pas.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Notes"))
        .visible(false)
        .build();
    Box::new(Health {
        backend: Rc::clone(backend),
        group,
        rows: RefCell::new(Vec::new()),
    })
}

impl FeatureGroup for Health {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {
        for row in self.rows.borrow_mut().drain(..) {
            self.group.remove(&row);
        }
        let issues = self.backend.borrow().health();
        let mut rows = self.rows.borrow_mut();
        for mut issue in issues {
            issue.message = gettext(&issue.message);
            let row = issue_row(&issue);
            self.group.add(&row);
            rows.push(row);
        }
        self.group.set_visible(!rows.is_empty());
    }
}
