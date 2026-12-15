//! Page de la fonctionnalité `local` (§4.8) : partages Samba de cet
//! ordinateur (serveur). Ajout et modification dans `edit`.

mod edit;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_network_shares::local::domain::{Access, LocalShare};

use crate::forms::{add_button, delete_button};
use crate::{FeatureGroup, Shared};

pub(crate) struct Inner {
    pub(crate) shared: Shared,
    list: adw::PreferencesGroup,
    rows: RefCell<Vec<gtk::Widget>>,
}

pub(crate) fn group(shared: &Shared) -> Box<dyn FeatureGroup> {
    let list = adw::PreferencesGroup::builder()
        .title(gettext("Shared folders"))
        .description(gettext("Folders of this computer shared on the network"))
        .build();
    let add = add_button(&gettext("Share a folder"));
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
    Box::new(LocalGroup { inner })
}

impl Inner {
    fn row(self: &Rc<Self>, index: usize, share: &LocalShare) -> adw::ActionRow {
        let access = match &share.access {
            Access::Guest => gettext("Guest access"),
            Access::Users { .. } => gettext("Selected users"),
            Access::Dedicated { .. } => gettext("Dedicated account"),
        };
        let row = adw::ActionRow::builder()
            .title(glfos_ui_kit::gtk_text(&share.name).as_ref())
            .subtitle(glfos_ui_kit::gtk_text(&format!("{} ({access})", share.path)).as_ref())
            .use_markup(false)
            .activatable(true)
            .build();
        let delete = delete_button(&gettext("Stop sharing"));
        let weak = Rc::downgrade(self);
        delete.connect_clicked(move |_| {
            if let Some(inner) = weak.upgrade() {
                inner
                    .shared
                    .backend
                    .borrow_mut()
                    .features_mut()
                    .local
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

struct LocalGroup {
    inner: Rc<Inner>,
}

impl FeatureGroup for LocalGroup {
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
        let items: Vec<LocalShare> = inner
            .shared
            .backend
            .borrow()
            .features()
            .local
            .items()
            .to_vec();
        for (index, share) in items.iter().enumerate() {
            let row = inner.row(index, share);
            inner.list.add(&row);
            inner.rows.borrow_mut().push(row.upcast());
        }
        if items.is_empty() {
            let row = adw::ActionRow::builder()
                .title(gettext("No shared folder"))
                .build();
            inner.list.add(&row);
            inner.rows.borrow_mut().push(row.upcast());
        }
    }
}
