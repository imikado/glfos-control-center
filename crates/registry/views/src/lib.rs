//! Vues GTK des panneaux compilés (spec §4.7) : `views()`, pour l'application.
//!
//! Inclut la même liste que `glfos-registry` (`../src/panels.rs`, seul point
//! d'inscription) avec son propre `glfos_panels!`. Seule crate autorisée à
//! dépendre des crates `ui` des panneaux (garde-fou de §4.7).

use std::cell::RefCell;
use std::rc::Rc;

use glfos_core::contract::Ports;
use glfos_panel_api::{PanelBackend, PanelDescriptor};
use glfos_panel_view::PanelView;

/// Un panneau prêt pour la fenêtre principale.
pub struct RegisteredPanel {
    /// Descripteur statique.
    pub descriptor: &'static PanelDescriptor,
    /// Backend partagé entre la fenêtre et la vue (thread GTK uniquement).
    pub backend: Rc<RefCell<dyn PanelBackend>>,
    /// Vue GTK, construite à la première ouverture (`build`).
    pub view: Box<dyn PanelView>,
}

macro_rules! glfos_panels {
    ($( $(#[$meta:meta])* $id:ident => $core:ident, $ui:ident; )*) => {
        /// Panneaux compilés avec leur vue GTK, dans l'ordre d'inscription.
        #[allow(unused_mut, unused_variables)]
        pub fn views(ports: &Ports) -> Vec<RegisteredPanel> {
            let mut out = Vec::new();
            $( $(#[$meta])* {
                let backend = Rc::new(RefCell::new(
                    glfos_registry::cores::$core::backend(ports),
                ));
                let view = $ui::view(Rc::clone(&backend));
                out.push(RegisteredPanel {
                    descriptor: glfos_registry::cores::$core::descriptor(),
                    backend,
                    view,
                });
            } )*
            out
        }
    };
}

include!("../../src/panels.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_core::SystemPaths;

    #[test]
    fn views_match_the_registry() {
        // Construire une vue n'ouvre aucun affichage : seul `build()` en a besoin.
        let ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
        let views = views(&ports);
        let ids: Vec<_> = views.iter().map(|p| p.descriptor.id).collect();
        // Les dev-dependencies (testkit, helper) activent `glfos-registry/demo`
        // sans activer la feature `demo` de ce crate (unification des
        // features de Cargo) : le panneau Démo n'est attendu ici que si ce
        // crate l'a lui-même (BUG-IMPL-20-003).
        let expected: Vec<_> = glfos_registry::descriptors()
            .iter()
            .map(|d| d.id)
            .filter(|id| cfg!(feature = "demo") || *id != "demo")
            .collect();
        assert_eq!(ids, expected);
        for panel in &views {
            assert_eq!(panel.backend.borrow().descriptor().id, panel.descriptor.id);
        }
    }
}
