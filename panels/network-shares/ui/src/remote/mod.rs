//! Page de la fonctionnalité `remote` (§4.8) : liste des partages distants
//! montés (CIFS). L'ajout et la modification passent par `edit`.

mod edit;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_network_shares::remote::domain::{MountBehavior, RemoteShare};

use crate::forms::{add_button, delete_button};
use crate::{FeatureGroup, Shared};

pub(crate) struct Inner {
    pub(crate) shared: Shared,
    list: adw::PreferencesGroup,
    rows: RefCell<Vec<gtk::Widget>>,
}

pub(crate) fn group(shared: &Shared) -> Box<dyn FeatureGroup> {
    let list = adw::PreferencesGroup::builder()
        .title(gettext("Remote shares"))
        .description(gettext("Folders of other computers, mounted on this one"))
        .build();
    let add = add_button(&gettext("Add a remote share"));
    list.set_header_suffix(Some(&add));
    let inner = Rc::new(Inner {
        shared: shared.clone(),
        list,
        rows: RefCell::new(Vec::new()),
    });
    let weak = Rc::downgrade(&inner);
    add.connect_clicked(move |_| {
        if let Some(inner) = weak.upgrade() {
            edit::open(&inner, None);
        }
    });
    Box::new(RemoteGroup { inner })
}

impl Inner {
    fn row(self: &Rc<Self>, index: usize, share: &RemoteShare) -> adw::ActionRow {
        let when = match share.behavior {
            MountBehavior::Boot => gettext("Mounted at boot"),
            MountBehavior::OnAccess => gettext("Mounted on access"),
        };
        let row = adw::ActionRow::builder()
            .title(glfos_ui_kit::gtk_text(&share.label).as_ref())
            .subtitle(
                glfos_ui_kit::gtk_text(&format!(
                    "{} → {} ({when})",
                    share.address, share.mount_path
                ))
                .as_ref(),
            )
            .use_markup(false)
            .activatable(true)
            .build();
        let delete = delete_button(&gettext("Delete the share"));
        let weak = Rc::downgrade(self);
        delete.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                inner
                    .shared
                    .backend
                    .borrow_mut()
                    .features_mut()
                    .remote
                    .remove(index);
                inner.shared.changed();
            }
        });
        row.add_suffix(&delete);
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let weak = Rc::downgrade(self);
        row.connect_activated(move |_| {
            if let Some(inner) = weak.upgrade() {
                edit::open(&inner, Some(index));
            }
        });
        row
    }
}

struct RemoteGroup {
    inner: Rc<Inner>,
}

impl FeatureGroup for RemoteGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.inner.list.clone()]
    }

    fn refresh(&self) {
        let inner = &self.inner;
        for row in inner.rows.borrow_mut().drain(..) {
            inner.list.remove(&row);
        }
        let ready = inner.shared.backend.borrow().is_ready();
        inner.list.set_sensitive(ready);
        let items: Vec<RemoteShare> = inner
            .shared
            .backend
            .borrow()
            .features()
            .remote
            .items()
            .to_vec();
        for (index, share) in items.iter().enumerate() {
            let row = inner.row(index, share);
            inner.list.add(&row);
            inner.rows.borrow_mut().push(row.upcast());
        }
        if items.is_empty() {
            let row = adw::ActionRow::builder()
                .title(gettext("No remote share"))
                .build();
            inner.list.add(&row);
            inner.rows.borrow_mut().push(row.upcast());
        }
    }
}
