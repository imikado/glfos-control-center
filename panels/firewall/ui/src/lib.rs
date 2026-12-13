//! Panneau « Firewall » (`firewall`) : pages GTK (`PanelView`, §4.3).
//!
//! Généré par `cargo xtask new-panel`. La page d'accueil ne fait que
//! **disposer** les pages des fonctionnalités (§4.8) ; chaque fonctionnalité
//! a son module, du même nom que dans la crate `core`.

mod global;
mod interfaces;
mod presets;
mod rules;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_api::{Availability, PanelBackend};
use glfos_panel_firewall::Backend;
use glfos_panel_view::{PanelView, ViewContext};

/// Page d'une fonctionnalité, disposée par la page d'accueil.
trait FeatureGroup {
    /// Groupe de lignes de la fonctionnalité.
    fn widget(&self) -> adw::PreferencesGroup;
    /// Met à jour les widgets d'après le backend.
    fn refresh(&self);
}

/// Pages de toutes les fonctionnalités, dans l'ordre d'affichage.
fn groups(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Vec<Box<dyn FeatureGroup>> {
    vec![
        global::group(backend, ctx),
        rules::group(backend, ctx),
        presets::group(backend, ctx),
        interfaces::group(backend, ctx),
        // xtask:groups (cargo xtask new-feature)
    ]
}

/// Convention du registre : construit la vue à partir du backend partagé.
pub fn view(backend: Rc<RefCell<Backend>>) -> Box<dyn PanelView> {
    Box::new(HomeView {
        backend,
        status: RefCell::new(None),
        groups: RefCell::new(Vec::new()),
    })
}

/// Page d'accueil du panneau.
struct HomeView {
    backend: Rc<RefCell<Backend>>,
    status: RefCell<Option<adw::Banner>>,
    groups: RefCell<Vec<Box<dyn FeatureGroup>>>,
}

impl PanelView for HomeView {
    fn build(&self, ctx: &ViewContext) -> gtk::Widget {
        let status = adw::Banner::new("");
        let page = adw::PreferencesPage::new();
        let groups = groups(&self.backend, ctx);
        for group in &groups {
            page.add(&group.widget());
        }
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&status);
        content.append(&page);
        *self.status.borrow_mut() = Some(status);
        *self.groups.borrow_mut() = groups;
        self.refresh();
        content.upcast()
    }

    fn refresh(&self) {
        if let Some(status) = self.status.borrow().as_ref() {
            match self.backend.borrow().availability() {
                Availability::Degraded(issues) => {
                    let title = issues
                        .first()
                        .map(|i| gettext(&i.message))
                        .unwrap_or_default();
                    status.set_title(&title);
                    status.set_revealed(true);
                }
                _ => status.set_revealed(false),
            }
        }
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
