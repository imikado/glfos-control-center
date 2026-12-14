//! Panneau « Firewall » (`firewall`) : pages GTK (`PanelView`, §4.3).
//!
//! La page d'accueil ne fait que **disposer** les pages des fonctionnalités
//! (§4.8) ; chaque fonctionnalité a son module, du même nom que dans la crate
//! `core`.

mod interfaces;
mod presets;
mod rules;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use glfos_panel_firewall::Backend;
use glfos_panel_view::{PanelView, ViewContext};

/// Rafraîchit toutes les pages du panneau (une page qui en modifie une autre,
/// par exemple les presets qui ajoutent des règles).
pub(crate) type RefreshAll = Rc<dyn Fn()>;

/// Page d'une fonctionnalité, disposée par la page d'accueil.
pub(crate) trait FeatureGroup {
    /// Groupes de lignes de la fonctionnalité, dans l'ordre d'affichage.
    fn widgets(&self) -> Vec<adw::PreferencesGroup>;
    /// Met à jour les widgets d'après le backend.
    fn refresh(&self);
}

type Groups = Rc<RefCell<Vec<Box<dyn FeatureGroup>>>>;

/// Pages de toutes les fonctionnalités, dans l'ordre d'affichage.
fn groups(
    backend: &Rc<RefCell<Backend>>,
    ctx: &ViewContext,
    refresh_all: &RefreshAll,
) -> Vec<Box<dyn FeatureGroup>> {
    vec![
        rules::group(backend, ctx, refresh_all),
        presets::group(backend, ctx, refresh_all),
        interfaces::group(backend, ctx),
        // xtask:groups (cargo xtask new-feature)
    ]
}

/// Convention du registre : construit la vue à partir du backend partagé.
pub fn view(backend: Rc<RefCell<Backend>>) -> Box<dyn PanelView> {
    Box::new(HomeView {
        backend,
        groups: Rc::new(RefCell::new(Vec::new())),
    })
}

/// Page d'accueil du panneau.
struct HomeView {
    backend: Rc<RefCell<Backend>>,
    groups: Groups,
}

impl PanelView for HomeView {
    fn build(&self, ctx: &ViewContext) -> gtk::Widget {
        let page = adw::PreferencesPage::new();
        let weak = Rc::downgrade(&self.groups);
        let refresh_all: RefreshAll = Rc::new(move || {
            if let Some(groups) = weak.upgrade() {
                for group in groups.borrow().iter() {
                    group.refresh();
                }
            }
        });
        let built = groups(&self.backend, ctx, &refresh_all);
        for group in &built {
            for widget in group.widgets() {
                page.add(&widget);
            }
        }
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&page);
        page.set_vexpand(true);
        *self.groups.borrow_mut() = built;
        self.refresh();
        content.upcast()
    }

    fn refresh(&self) {
        // Le message `Degraded` est affiché par la liste des problèmes de
        // l'application : pas de bannière propre au panneau (BUG-QA-01-002).
        for group in self.groups.borrow().iter() {
            group.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_core::contract::Ports;
    use glfos_core::SystemPaths;
    use glfos_panel_api::PanelBackend;

    /// Construire la vue n'ouvre aucun affichage : seul `build()` en a besoin
    /// (tests d'interface sans affichage : équipe Tests, §8.2).
    #[test]
    fn view_is_built_from_the_backend() {
        let ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
        let backend = Rc::new(RefCell::new(glfos_panel_firewall::backend(&ports)));
        let _view = view(Rc::clone(&backend));
        assert_eq!(backend.borrow().descriptor().id, "firewall");
    }
}
