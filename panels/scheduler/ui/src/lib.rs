//! Panneau « Processeur » (`scheduler`) : pages GTK (`PanelView`, §4.3).
//!
//! Panneau à **réglages immédiats** (§3.3) : pas de modification en attente,
//! les changements agissent au clic et l'état affiché est relu du service.
//! La page d'accueil ne fait que **disposer** les pages des fonctionnalités
//! (§4.8) ; chacune a son module, du même nom que dans la crate `core`.

mod boot;
mod hub;
mod labels;
mod live;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use glfos_panel_api::PanelBackend;
use glfos_panel_scheduler::Backend;
use glfos_panel_view::{PanelView, ViewContext};

use hub::{FeatureGroup, Hub};

/// Convention du registre : construit la vue à partir du backend partagé.
pub fn view(backend: Rc<RefCell<Backend>>) -> Box<dyn PanelView> {
    Box::new(HomeView {
        backend,
        hub: RefCell::new(None),
    })
}

/// Page d'accueil du panneau.
struct HomeView {
    backend: Rc<RefCell<Backend>>,
    hub: RefCell<Option<Rc<Hub>>>,
}

/// Bascule entre les pages et l'explication d'un problème. Pas de page vide :
/// le panneau reste visible et dit le problème en clair (`scx_loader` absent,
/// noyau sans sched-ext, lecture en échec).
struct Problems {
    backend: Rc<RefCell<Backend>>,
    stack: gtk::Stack,
    status: adw::StatusPage,
}

impl FeatureGroup for Problems {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![]
    }

    fn refresh(&self) {
        let issues = self.backend.borrow().health();
        match issues.first() {
            Some(first) => {
                let first = Some(first);
                self.status.set_title(
                    &first
                        .map(|i| labels::issue_text(&i.message))
                        .unwrap_or_default(),
                );
                let detail = first
                    .and_then(|i| i.detail.as_deref())
                    .map(labels::issue_text);
                self.status.set_description(detail.as_deref());
                self.stack.set_visible_child_name("problem");
            }
            None => self.stack.set_visible_child_name("main"),
        }
    }
}

impl PanelView for HomeView {
    fn build(&self, ctx: &ViewContext) -> gtk::Widget {
        let hub = Hub::new(Rc::clone(&self.backend), Rc::clone(&ctx.services));
        let page = adw::PreferencesPage::new();
        let mut groups: Vec<Rc<dyn FeatureGroup>> = vec![live::group(&hub), boot::group(&hub)];
        for group in &groups {
            for widget in group.widgets() {
                page.add(&widget);
            }
        }

        let status = adw::StatusPage::builder()
            .icon_name("dialog-warning-symbolic")
            .build();
        let stack = gtk::Stack::new();
        stack.add_named(&page, Some("main"));
        stack.add_named(&status, Some("problem"));
        groups.push(Rc::new(Problems {
            backend: Rc::clone(&self.backend),
            stack: stack.clone(),
            status,
        }));
        hub.set_groups(groups);

        hub.start_polling(&stack);
        *self.hub.borrow_mut() = Some(hub);
        self.refresh();
        stack.upcast()
    }

    fn refresh(&self) {
        if let Some(hub) = self.hub.borrow().as_ref() {
            hub.refresh();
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
        let backend = Rc::new(RefCell::new(glfos_panel_scheduler::backend(&ports)));
        let _view = view(Rc::clone(&backend));
        assert_eq!(backend.borrow().descriptor().id, "scheduler");
    }
}
