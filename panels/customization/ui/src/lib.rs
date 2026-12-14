//! Panneau « Personnalisation » (`customization`) : pages GTK (`PanelView`,
//! §4.3).
//!
//! La page d'accueil ne fait que **disposer** les pages des fonctionnalités
//! (§4.8) ; chaque fonctionnalité a son module, du même nom que dans la crate
//! `core`. Les réglages sont **différés** : ils rejoignent les modifications
//! en attente et s'appliquent avec le bouton Appliquer de la fenêtre.

mod advanced;
mod channel;
mod desktop;
mod health;
mod modules;
mod profile;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::{bind_textdomain_codeset, bindtextdomain, gettext};
use glfos_panel_api::{Availability, PanelBackend};
use glfos_panel_customization::Backend;
use glfos_panel_view::{PanelView, ViewContext};
use glfos_ui_kit::issues::issues_group;

/// Rafraîchit toutes les pages du panneau (changer de profil change les
/// applications, par exemple).
pub(crate) type RefreshAll = Rc<dyn Fn()>;

/// Page d'une fonctionnalité, disposée par la page d'accueil.
pub(crate) trait FeatureGroup {
    /// Groupes de lignes de la fonctionnalité, dans l'ordre d'affichage.
    fn widgets(&self) -> Vec<adw::PreferencesGroup>;
    /// Met à jour les widgets d'après le backend.
    fn refresh(&self);
}

/// Pages de toutes les fonctionnalités, dans l'ordre d'affichage.
fn groups(
    backend: &Rc<RefCell<Backend>>,
    ctx: &ViewContext,
    refresh_all: &RefreshAll,
) -> Vec<Box<dyn FeatureGroup>> {
    vec![
        health::group(backend),
        profile::group(backend, ctx, refresh_all),
        modules::group(backend, ctx),
        desktop::group(backend, ctx),
        channel::group(backend, ctx),
        advanced::group(backend, ctx, refresh_all),
        // xtask:groups (cargo xtask new-feature)
    ]
}

/// Lie les domaines gettext des catalogues de glf-os (libellés publiés avec
/// le catalogue). Un échec est sans effet : les libellés restent en anglais.
fn bind_catalog_domains(backend: &Backend) {
    for (domain, dir) in backend.text_domains() {
        if bindtextdomain(domain, dir).is_ok() {
            let _ = bind_textdomain_codeset(domain, "UTF-8");
        }
    }
}

/// Convention du registre : construit la vue à partir du backend partagé.
pub fn view(backend: Rc<RefCell<Backend>>) -> Box<dyn PanelView> {
    Box::new(HomeView {
        backend,
        parts: RefCell::new(None),
    })
}

/// Pièces de la page, créées par `build()`.
struct Parts {
    stack: gtk::Stack,
    problem: adw::Bin,
    groups: Rc<RefCell<Vec<Box<dyn FeatureGroup>>>>,
}

/// Page d'accueil du panneau.
struct HomeView {
    backend: Rc<RefCell<Backend>>,
    parts: RefCell<Option<Parts>>,
}

impl PanelView for HomeView {
    fn build(&self, ctx: &ViewContext) -> gtk::Widget {
        bind_catalog_domains(&self.backend.borrow());
        let built: Rc<RefCell<Vec<Box<dyn FeatureGroup>>>> = Rc::new(RefCell::new(Vec::new()));
        let weak = Rc::downgrade(&built);
        let refreshing = Rc::new(Cell::new(false));
        let refresh_all: RefreshAll = Rc::new(move || {
            if refreshing.replace(true) {
                return;
            }
            if let Some(groups) = weak.upgrade() {
                for group in groups.borrow().iter() {
                    group.refresh();
                }
            }
            refreshing.set(false);
        });
        let page = adw::PreferencesPage::new();
        let all = groups(&self.backend, ctx, &refresh_all);
        for group in &all {
            for widget in group.widgets() {
                page.add(&widget);
            }
        }
        *built.borrow_mut() = all;

        let problem = adw::Bin::new();
        let stack = gtk::Stack::new();
        stack.add_named(&page, Some("main"));
        stack.add_named(&problem, Some("problem"));
        *self.parts.borrow_mut() = Some(Parts {
            stack: stack.clone(),
            problem,
            groups: built,
        });
        self.refresh();
        stack.upcast()
    }

    fn refresh(&self) {
        let parts = self.parts.borrow();
        let Some(parts) = parts.as_ref() else {
            return;
        };
        let backend = self.backend.borrow();
        // Un panneau illisible n'affiche pas de pages vides : il dit pourquoi
        // et reste en lecture seule (§4.3).
        match backend.availability() {
            Availability::Degraded(issues) => {
                let translated: Vec<_> = issues
                    .into_iter()
                    .map(|mut i| {
                        i.message = gettext(&i.message);
                        i
                    })
                    .collect();
                let page = adw::PreferencesPage::new();
                page.add(&issues_group(
                    &gettext("The Customization settings cannot be read"),
                    &translated,
                ));
                parts.problem.set_child(Some(&page));
                parts.stack.set_visible_child_name("problem");
            }
            _ => {
                parts.stack.set_visible_child_name("main");
                // Remarques sans gravité : modifications à la main, mode avancé masqué.
                drop(backend);
                for group in parts.groups.borrow().iter() {
                    group.refresh();
                }
            }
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
        let backend = Rc::new(RefCell::new(glfos_panel_customization::backend(&ports)));
        let _view = view(Rc::clone(&backend));
        assert_eq!(backend.borrow().descriptor().id, "customization");
    }
}
