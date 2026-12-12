//! Panneau de démonstration : pages GTK (`PanelView`), exemple vivant du
//! contrat de la crate `ui` d'un panneau (§4.3, §4.8).

mod message;

use std::cell::RefCell;
use std::rc::Rc;

use glfos_panel_demo::Backend;
use glfos_panel_view::PanelView;

/// Convention du registre : construit la vue à partir du backend partagé.
pub fn view(backend: Rc<RefCell<Backend>>) -> Box<dyn PanelView> {
    Box::new(message::DemoView::new(backend))
}
