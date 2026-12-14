//! Page de la fonctionnalité `missing` (§4.8) : montages configurés dont la
//! partition est absente, avec suppression proposée.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_disks::Backend;
use glfos_panel_view::ViewContext;

use crate::shared::glib_escape;
use crate::FeatureGroup;

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Missing partitions"))
        .description(gettext(
            "These mounts are configured but their partition was not found. Disconnected drives are listed too.",
        ))
        .visible(false)
        .build();
    let remove = gtk::Button::builder()
        .label(gettext("Remove these mounts"))
        .css_classes(["destructive-action"])
        .build();
    group.set_header_suffix(Some(&remove));
    let this = Rc::new(MissingGroup {
        backend: Rc::clone(backend),
        group,
        rows: RefCell::new(Vec::new()),
    });
    {
        let backend = Rc::clone(backend);
        let services = Rc::clone(&ctx.services);
        let this = Rc::clone(&this);
        remove.connect_clicked(move |_| {
            let removed = backend.borrow_mut().remove_missing_mounts();
            if removed > 0 {
                services.pending_changed();
            }
            this.refresh();
        });
    }
    Box::new(Shared(this))
}

struct MissingGroup {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ActionRow>>,
}

impl MissingGroup {
    fn refresh(&self) {
        for row in self.rows.borrow_mut().drain(..) {
            self.group.remove(&row);
        }
        let missing = self.backend.borrow().missing_mounts();
        self.group.set_visible(!missing.is_empty());
        let mut rows = self.rows.borrow_mut();
        for m in missing {
            let row = adw::ActionRow::builder()
                .title(glib_escape(&m.mount_point))
                .subtitle(glib_escape(&m.device))
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
            self.group.add(&row);
            rows.push(row);
        }
    }
}

struct Shared(Rc<MissingGroup>);

impl FeatureGroup for Shared {
    fn widget(&self) -> adw::PreferencesGroup {
        self.0.group.clone()
    }

    fn refresh(&self) {
        self.0.refresh();
    }
}
