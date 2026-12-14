//! Page de la fonctionnalité `inventory` (§4.8) : les disques et leurs
//! partitions, en lecture seule.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_disks::shared::Block;
use glfos_panel_disks::Backend;
use glfos_panel_view::ViewContext;

use crate::shared::glib_escape;
use crate::shared::units::human_size;
use crate::FeatureGroup;

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, _ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Disks"))
        .description(gettext("Disks and partitions detected on this computer"))
        .build();
    Box::new(InventoryGroup {
        backend: Rc::clone(backend),
        group,
        rows: RefCell::new(Vec::new()),
    })
}

struct InventoryGroup {
    backend: Rc<RefCell<Backend>>,
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ExpanderRow>>,
}

fn disk_title(disk: &Block) -> String {
    disk.model.clone().unwrap_or_else(|| disk.path.clone())
}

fn volume_title(volume: &Block) -> String {
    match (&volume.label, &volume.fs_type) {
        (Some(label), _) => label.clone(),
        (None, Some(_)) => volume.path.clone(),
        (None, None) => gettext("Unformatted"),
    }
}

impl FeatureGroup for InventoryGroup {
    fn widget(&self) -> adw::PreferencesGroup {
        self.group.clone()
    }

    fn refresh(&self) {
        for row in self.rows.borrow_mut().drain(..) {
            self.group.remove(&row);
        }
        let backend = self.backend.borrow();
        let mut rows = self.rows.borrow_mut();
        for disk in backend.features().inventory.disks() {
            let row = adw::ExpanderRow::builder()
                .title(glib_escape(&disk_title(disk)))
                .subtitle(glib_escape(&format!(
                    "{} · {}",
                    disk.path,
                    human_size(disk.size)
                )))
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("drive-harddisk-symbolic"));
            if disk.children.is_empty() {
                row.add_row(
                    &adw::ActionRow::builder()
                        .title(gettext("No partition"))
                        .build(),
                );
            }
            for part in &disk.children {
                let mut details = vec![human_size(part.size)];
                if let Some(fs) = &part.fs_type {
                    details.push(fs.clone());
                }
                let mounts = part.all_mountpoints();
                if !mounts.is_empty() {
                    details.push(mounts.join(", "));
                }
                row.add_row(
                    &adw::ActionRow::builder()
                        .title(glib_escape(&volume_title(part)))
                        .subtitle(glib_escape(&format!(
                            "{} · {}",
                            part.path,
                            details.join(" · ")
                        )))
                        .build(),
                );
            }
            self.group.add(&row);
            rows.push(row);
        }
    }
}
