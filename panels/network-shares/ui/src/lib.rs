//! Panneau « Network Shares » (`network-shares`) : pages GTK (`PanelView`, §4.3).
//!
//! La page d'accueil ne fait que **disposer** les pages des fonctionnalités
//! (§4.8) ; chaque fonctionnalité a son module, du même nom que dans la crate
//! `core`.

mod bookmarks;
mod credentials;
mod discovery;
mod forms;
mod local;
mod remote;
mod requirements;
mod shared;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_api::{Availability, PanelBackend};
use glfos_panel_network_shares::Backend;
use glfos_panel_view::{PanelView, ViewContext};

/// Rafraîchit toutes les pages du panneau.
pub(crate) type RefreshAll = Rc<dyn Fn()>;

/// Ce que les pages partagent : backend, contexte de la fenêtre, rafraîchissement.
#[derive(Clone)]
pub(crate) struct Shared {
    pub(crate) backend: Rc<RefCell<Backend>>,
    pub(crate) ctx: ViewContext,
    pub(crate) refresh_all: RefreshAll,
}

impl Shared {
    /// Après une modification : pastille d'attente et rafraîchissement.
    pub(crate) fn changed(&self) {
        self.ctx.services.pending_changed();
        (self.refresh_all)();
    }
}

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
    let shared = Shared {
        backend: Rc::clone(backend),
        ctx: ctx.clone(),
        refresh_all: Rc::clone(refresh_all),
    };
    vec![
        requirements::group(backend),
        remote::group(&shared),
        local::group(&shared),
        credentials::group(&shared),
        discovery::group(),
        bookmarks::group(),
        // xtask:groups (cargo xtask new-feature)
    ]
}

/// Convention du registre : construit la vue à partir du backend partagé.
pub fn view(backend: Rc<RefCell<Backend>>) -> Box<dyn PanelView> {
    Box::new(HomeView {
        backend,
        status: RefCell::new(None),
        groups: Rc::new(RefCell::new(Vec::new())),
    })
}

/// Page d'accueil du panneau.
struct HomeView {
    backend: Rc<RefCell<Backend>>,
    status: RefCell<Option<adw::Banner>>,
    groups: Groups,
}

impl PanelView for HomeView {
    fn build(&self, ctx: &ViewContext) -> gtk::Widget {
        let status = adw::Banner::new("");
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
        content.append(&status);
        content.append(&page);
        page.set_vexpand(true);
        *self.status.borrow_mut() = Some(status);
        *self.groups.borrow_mut() = built;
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
                    status.set_title(&glfos_ui_kit::gtk_text(&title));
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
        let backend = Rc::new(RefCell::new(glfos_panel_network_shares::backend(&ports)));
        let _view = view(Rc::clone(&backend));
        assert_eq!(backend.borrow().descriptor().id, "network-shares");
    }
}
