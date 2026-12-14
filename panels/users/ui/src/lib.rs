//! Panneau « Utilisateurs » (`users`) : pages GTK (`PanelView`, §4.3).
//!
//! La page d'accueil ne fait que **disposer** les pages des fonctionnalités
//! (§4.8) ; chaque fonctionnalité a son module, du même nom que dans la crate
//! `core`. Les réglages sont **différés** : ils rejoignent les modifications
//! en attente et s'appliquent avec le bouton Appliquer de la fenêtre.
//!
//! Les lignes de comptes (`accounts`) accueillent les cases de groupes
//! (`groups`) et la confirmation de suppression (`home`).

mod accounts;
mod groups;
mod health;
mod home;
mod shared;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::{bind_textdomain_codeset, bindtextdomain, gettext};
use glfos_panel_api::{Availability, PanelBackend};
use glfos_panel_users::Backend;
use glfos_panel_view::{PanelView, ViewContext};
use glfos_ui_kit::issues::issues_group;

/// Page d'une fonctionnalité, disposée par la page d'accueil.
pub(crate) trait FeatureGroup {
    /// Groupes de lignes de la fonctionnalité, dans l'ordre d'affichage.
    fn widgets(&self) -> Vec<adw::PreferencesGroup>;
    /// Met à jour les widgets d'après le backend.
    fn refresh(&self);
}

/// Pages de toutes les fonctionnalités, dans l'ordre d'affichage.
fn groups(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Vec<Box<dyn FeatureGroup>> {
    vec![
        health::group(backend),
        accounts::group(
            backend,
            ctx,
            groups::extension(backend, ctx),
            home::confirmation(backend, ctx),
        ),
        // xtask:groups (cargo xtask new-feature)
    ]
}

/// Lie le domaine gettext des libellés de groupes publiés par glf-os. Un
/// échec est sans effet : les libellés restent en anglais.
fn bind_catalog_domain(backend: &Backend) {
    let (domain, dir) = backend.text_domain();
    if bindtextdomain(domain, dir).is_ok() {
        let _ = bind_textdomain_codeset(domain, "UTF-8");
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
    groups: Vec<Box<dyn FeatureGroup>>,
}

/// Page d'accueil du panneau.
struct HomeView {
    backend: Rc<RefCell<Backend>>,
    parts: RefCell<Option<Parts>>,
}

impl PanelView for HomeView {
    fn build(&self, ctx: &ViewContext) -> gtk::Widget {
        bind_catalog_domain(&self.backend.borrow());
        let page = adw::PreferencesPage::new();
        let all = groups(&self.backend, ctx);
        for group in &all {
            for widget in group.widgets() {
                page.add(&widget);
            }
        }
        let problem = adw::Bin::new();
        let stack = gtk::Stack::new();
        stack.add_named(&page, Some("main"));
        stack.add_named(&problem, Some("problem"));
        *self.parts.borrow_mut() = Some(Parts {
            stack: stack.clone(),
            problem,
            groups: all,
        });
        self.refresh();
        stack.upcast()
    }

    fn refresh(&self) {
        let parts = self.parts.borrow();
        let Some(parts) = parts.as_ref() else {
            return;
        };
        // Un panneau illisible n'affiche pas de pages vides : il dit pourquoi
        // et reste en lecture seule (§4.3).
        let availability = self.backend.borrow().availability();
        match availability {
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
                    &gettext("The user accounts cannot be read"),
                    &translated,
                ));
                parts.problem.set_child(Some(&page));
                parts.stack.set_visible_child_name("problem");
            }
            _ => {
                parts.stack.set_visible_child_name("main");
                for group in &parts.groups {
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
        let backend = Rc::new(RefCell::new(glfos_panel_users::backend(&ports)));
        let _view = view(Rc::clone(&backend));
        assert_eq!(backend.borrow().descriptor().id, "users");
    }
}
