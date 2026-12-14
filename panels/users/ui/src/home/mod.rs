//! Page de la fonctionnalité `home` (§4.8) : confirmation de la suppression
//! d'un compte et choix du dossier personnel (le garder ou l'effacer).

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_users::Backend;
use glfos_panel_view::{ViewContext, ViewServices};

use crate::shared::DeleteConfirm;

/// Confirmation de suppression, point d'extension des lignes de comptes.
pub(crate) fn confirmation(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> DeleteConfirm {
    let (backend, services) = (Rc::clone(backend), Rc::clone(&ctx.services));
    Rc::new(move |parent, name, done| confirm_delete(parent, &backend, &services, name, done))
}

/// Demande confirmation, puis marque le compte pour suppression. `done` est
/// appelé après un choix, pour rafraîchir la page.
fn confirm_delete(
    parent: &gtk::Button,
    backend: &Rc<RefCell<Backend>>,
    services: &Rc<dyn ViewServices>,
    name: &str,
    done: Box<dyn Fn()>,
) {
    let dialog = adw::AlertDialog::builder()
        .heading(gettext("Delete this account?"))
        .body(gettext(
            "The account is deleted when the changes are applied. Choose what happens to its personal folder.",
        ))
        .close_response("cancel")
        .default_response("cancel")
        .build();
    dialog.add_responses(&[
        ("cancel", &gettext("Cancel")),
        ("keep", &gettext("Delete, keep the folder")),
        ("delete", &gettext("Delete with the folder")),
    ]);
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    let (backend, services, name) = (Rc::clone(backend), Rc::clone(services), name.to_owned());
    dialog.connect_response(None, move |_, response| {
        let delete_home = match response {
            "keep" => false,
            "delete" => true,
            _ => return,
        };
        let result = backend.borrow_mut().delete_account(&name, delete_home);
        match result {
            Ok(()) => {
                if delete_home && backend.borrow().home_deletion_deferred() {
                    services.toast(&gettext(
                        "The folder is kept: the account is removed at the next restart",
                    ));
                }
                services.pending_changed();
                done();
            }
            Err(problem) => services.toast(&gettext(problem.message())),
        }
    });
    dialog.present(Some(parent));
}
