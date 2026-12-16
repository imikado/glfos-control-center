#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Pages GTK de chaque panneau compilé, sans affichage réel (TEST-20, §8.2).
//!
//! Pour chaque panneau du registre : backend chargé depuis une installation
//! neuve factice (`MemFs`), page construite dans une fenêtre hôte, rafraîchie,
//! puis le même parcours après un échec de lecture (`Degraded`, jamais vide)
//! et après `discard`. Les erreurs GTK sont fatales (`G_DEBUG=fatal-warnings`
//! posé par `init`). Aides communes : `crates/ui-kit/tests/common`.

#[path = "../../../ui-kit/tests/common/mod.rs"]
mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use common::*;
use glfos_core::contract::Ports;
use glfos_panel_api::PanelError;
use glfos_panel_testkit::{NixosTree, TestPorts};
use glfos_panel_view::{ViewContext, ViewServices};
use glfos_registry_views::{views, RegisteredPanel};

#[derive(Default)]
struct Services {
    toasts: Cell<u32>,
    errors: RefCell<Vec<String>>,
}

impl ViewServices for Services {
    fn toast(&self, _message: &str) {
        self.toasts.set(self.toasts.get() + 1);
    }
    fn pending_changed(&self) {}
    fn request_reload(&self) {}
    fn show_error(&self, title: &str, detail: &str) {
        self.errors.borrow_mut().push(format!("{title}: {detail}"));
    }
}

fn demo_ports() -> Ports {
    TestPorts::with_tree(&NixosTree::fresh_install())
        .demo_mode()
        .ports()
}

/// Construit la page du panneau dans une fenêtre hôte et la rafraîchit.
fn open(panel: &RegisteredPanel, services: &Rc<Services>) -> gtk::Widget {
    let nav = adw::NavigationView::new();
    let ctx = ViewContext {
        navigation: nav.clone(),
        services: services.clone(),
    };
    let page = panel.view.build(&ctx);
    let win = host_window();
    nav.push(&adw::NavigationPage::new(&page, panel.descriptor.id));
    win.set_content(Some(&nav));
    pump(100);
    panel.view.refresh();
    pump(100);
    page
}

fn all_panels_build_loaded() {
    let ports = demo_ports();
    for panel in views(&ports) {
        let id = panel.descriptor.id;
        let load = panel.backend.borrow().load_job();
        let loaded = load().unwrap_or_else(|e| panic!("{id}: demo load failed: {e}"));
        panel
            .backend
            .borrow_mut()
            .on_loaded(loaded)
            .unwrap_or_else(|e| panic!("{id}: on_loaded: {e}"));
        let services = Rc::new(Services::default());
        let page = open(&panel, &services);
        assert!(!all_texts(&page).is_empty(), "{id}: page without any text");
        assert!(
            !panel.backend.borrow().has_pending_changes(),
            "{id}: pending changes right after loading"
        );
        panel.backend.borrow_mut().discard();
        panel.view.refresh();
        pump(50);
        panel.view.set_visible(false);
        panel.view.set_visible(true);
        assert!(
            services.errors.borrow().is_empty(),
            "{id}: {:?}",
            services.errors.borrow()
        );
    }
}

fn all_panels_build_degraded() {
    let ports = demo_ports();
    for panel in views(&ports) {
        let id = panel.descriptor.id;
        panel
            .backend
            .borrow_mut()
            .on_load_failed(PanelError::UnexpectedLoaded);
        let services = Rc::new(Services::default());
        let page = open(&panel, &services);
        assert!(!all_texts(&page).is_empty(), "{id}: degraded page is empty");
        assert!(
            !panel.backend.borrow().has_pending_changes(),
            "{id}: a failed load must not create changes"
        );
    }
}

fn all_panels_build_before_loading() {
    // Fenêtre ouverte avant la fin du chargement : aucune erreur ni avertissement.
    let ports = demo_ports();
    for panel in views(&ports) {
        let services = Rc::new(Services::default());
        let _ = open(&panel, &services);
        assert!(
            services.errors.borrow().is_empty(),
            "{}",
            panel.descriptor.id
        );
    }
}

#[test]
fn panels_ui_headless() {
    run_scenarios(&[
        ("every_panel_builds_when_loaded", all_panels_build_loaded),
        (
            "every_panel_builds_when_degraded",
            all_panels_build_degraded,
        ),
        (
            "every_panel_builds_before_loading",
            all_panels_build_before_loading,
        ),
    ]);
}
