//! Page de la fonctionnalité `groups` (§4.8) : une case par groupe de la liste
//! fermée du catalogue, dans la ligne dépliable de chaque compte.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::{dgettext, gettext};
use glfos_customized::advanced::ADVANCED_DOMAIN;
use glfos_panel_users::Backend;
use glfos_panel_view::ViewContext;

use crate::shared::RowExtension;

/// Une case de groupe d'un compte.
struct GroupSwitch {
    account: String,
    group: String,
    row: adw::SwitchRow,
}

/// Cases de groupes d'un compte, branchées sur le backend.
fn rows(
    backend: &Rc<RefCell<Backend>>,
    ctx: &ViewContext,
    account: &str,
    updating: &Rc<Cell<bool>>,
) -> Vec<GroupSwitch> {
    let offered = backend.borrow().features().groups.offered().to_vec();
    offered
        .into_iter()
        .map(|group| {
            let row = adw::SwitchRow::builder()
                .title(glfos_ui_kit::gtk_text(&dgettext(ADVANCED_DOMAIN, &group.label)).as_ref())
                .subtitle(glfos_ui_kit::gtk_text(&group.id).as_ref())
                .build();
            let (backend, services, updating) = (
                Rc::clone(backend),
                Rc::clone(&ctx.services),
                Rc::clone(updating),
            );
            let (name, id) = (account.to_owned(), group.id.clone());
            row.connect_active_notify(move |row| {
                if updating.get() {
                    return;
                }
                let result = backend
                    .borrow_mut()
                    .set_account_group(&name, &id, row.is_active());
                match result {
                    Ok(()) => services.pending_changed(),
                    Err(_) => services.toast(&gettext("This group cannot be changed")),
                }
            });
            GroupSwitch {
                account: account.to_owned(),
                group: group.id,
                row,
            }
        })
        .collect()
}

/// Met la case d'après l'état du backend.
fn refresh_switch(backend: &Backend, switch: &GroupSwitch) {
    let state = backend.group_state(&switch.account, &switch.group);
    switch.row.set_active(state.active);
    switch.row.set_sensitive(!state.locked);
}

/// Les cases de groupes des comptes, point d'extension des lignes de comptes.
pub(crate) struct GroupsExtension {
    backend: Rc<RefCell<Backend>>,
    ctx: ViewContext,
    switches: RefCell<Vec<GroupSwitch>>,
}

/// Construit le point d'extension.
pub(crate) fn extension(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Rc<dyn RowExtension> {
    Rc::new(GroupsExtension {
        backend: Rc::clone(backend),
        ctx: ctx.clone(),
        switches: RefCell::new(Vec::new()),
    })
}

impl RowExtension for GroupsExtension {
    fn extend(&self, row: &adw::ExpanderRow, account: &str, updating: &Rc<Cell<bool>>) {
        for switch in rows(&self.backend, &self.ctx, account, updating) {
            row.add_row(&switch.row);
            self.switches.borrow_mut().push(switch);
        }
    }

    fn clear(&self) {
        self.switches.borrow_mut().clear();
    }

    fn refresh(&self) {
        let backend = self.backend.borrow();
        for switch in self.switches.borrow().iter() {
            refresh_switch(&backend, switch);
        }
    }
}
