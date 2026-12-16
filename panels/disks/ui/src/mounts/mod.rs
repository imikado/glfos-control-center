//! Page de la fonctionnalité `mounts` (§4.8) : montages configurés
//! (modification, suppression) et ajout d'un montage sur une partition.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_disks::shared::MountEntry;
use glfos_panel_disks::Backend;
use glfos_panel_view::ViewContext;
use glfos_ui_kit::marks;

use crate::shared::glib_escape;
use crate::shared::units::human_size;
use crate::FeatureGroup;

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Mounts"))
        .description(gettext(
            "Partitions mounted at startup. Changes are applied with the other pending changes.",
        ))
        .build();
    let volumes = adw::ComboRow::builder()
        .title(gettext("Partition to mount"))
        .build();
    let point = adw::EntryRow::builder()
        .title(gettext("Mount point"))
        .build();
    let add = gtk::Button::builder()
        .label(gettext("Add"))
        .valign(gtk::Align::Center)
        .css_classes(["suggested-action"])
        .build();
    point.add_suffix(&add);
    add.update_property(&[gtk::accessible::Property::Label(&gettext("Add the mount"))]);
    let state = Rc::new(State {
        backend: Rc::clone(backend),
        services: Rc::clone(&ctx.services),
        group: group.clone(),
        volumes: volumes.clone(),
        point: point.clone(),
        paths: RefCell::new(Vec::new()),
        rows: RefCell::new(Vec::new()),
    });
    {
        let state = Rc::clone(&state);
        volumes.connect_selected_notify(move |_| state.suggest());
    }
    {
        let state = Rc::clone(&state);
        add.connect_clicked(move |_| state.add());
    }
    {
        let state = Rc::clone(&state);
        point.connect_apply(move |_| state.add());
    }
    group.add(&volumes);
    group.add(&point);
    Box::new(MountsGroup { state })
}

struct State {
    backend: Rc<RefCell<Backend>>,
    services: Rc<dyn glfos_panel_view::ViewServices>,
    group: adw::PreferencesGroup,
    volumes: adw::ComboRow,
    point: adw::EntryRow,
    /// Chemins des partitions proposées, dans l'ordre de la liste.
    paths: RefCell<Vec<String>>,
    rows: RefCell<Vec<adw::ActionRow>>,
}

impl State {
    fn selected_path(&self) -> Option<String> {
        self.paths
            .borrow()
            .get(self.volumes.selected() as usize)
            .cloned()
    }

    fn suggest(&self) {
        let backend = self.backend.borrow();
        let suggestion = self.selected_path().and_then(|path| {
            backend
                .features()
                .inventory
                .volumes()
                .into_iter()
                .find(|v| v.path == path)
                .map(|v| backend.features().mounts.suggest(v))
        });
        self.point
            .set_text(&glfos_ui_kit::gtk_text(&suggestion.unwrap_or_default()));
    }

    fn add(self: &Rc<Self>) {
        let Some(path) = self.selected_path() else {
            return;
        };
        let text = self.point.text().to_string();
        let result = self.backend.borrow_mut().add_mount(&path, text.trim());
        match result {
            Ok(()) => {
                self.services.pending_changed();
                self.refresh();
            }
            Err(e) => self.services.toast(&gettext(&e.message)),
        }
    }

    fn refresh(self: &Rc<Self>) {
        for row in self.rows.borrow_mut().drain(..) {
            self.group.remove(&row);
        }
        let backend = self.backend.borrow();
        let features = backend.features();
        // Partitions qu'on peut monter : ni système, ni sans UUID.
        let mut labels = Vec::new();
        let mut paths = Vec::new();
        for vol in features.inventory.volumes() {
            if vol.holds_critical_mount() || vol.uuid.is_none() {
                continue;
            }
            let name = vol.label.clone().unwrap_or_else(|| vol.path.clone());
            labels.push(
                glfos_ui_kit::gtk_text(&format!("{name} ({}, {})", vol.path, human_size(vol.size)))
                    .into_owned(),
            );
            paths.push(vol.path.clone());
        }
        let strings: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.volumes
            .set_model(Some(&gtk::StringList::new(&strings)));
        self.volumes.set_sensitive(!paths.is_empty());
        self.point.set_sensitive(!paths.is_empty());
        *self.paths.borrow_mut() = paths;
        let mut rows = self.rows.borrow_mut();
        for (index, entry) in features.mounts.items().iter().enumerate() {
            let row = mount_row(self, index, entry);
            self.group.add(&row);
            rows.push(row);
        }
        drop(rows);
        drop(backend);
        if self.point.text().is_empty() {
            self.suggest();
        }
    }
}

fn mount_row(state: &Rc<State>, index: usize, entry: &MountEntry) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(glib_escape(&entry.mount_point))
        .subtitle(glib_escape(&format!(
            "{} · {}",
            entry.device, entry.fs_type
        )))
        .build();
    row.add_prefix(&gtk::Image::from_icon_name("folder-symbolic"));
    if state.backend.borrow().features().mounts.is_pending(entry) {
        row.add_suffix(&marks::pending_tag());
    }
    let remove = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .tooltip_text(gettext("Remove this mount"))
        .build();
    remove.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Remove this mount",
    ))]);
    {
        let state = Rc::clone(state);
        remove.connect_clicked(move |_| {
            state
                .backend
                .borrow_mut()
                .features_mut()
                .mounts
                .remove(index);
            state.services.pending_changed();
            state.refresh();
        });
    }
    let edit = gtk::Button::builder()
        .icon_name("document-edit-symbolic")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .tooltip_text(gettext("Change the mount point"))
        .build();
    edit.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Change the mount point",
    ))]);
    {
        let state = Rc::clone(state);
        let current = entry.mount_point.clone();
        edit.connect_clicked(move |button| edit_dialog(&state, index, &current, button));
    }
    row.add_suffix(&edit);
    row.add_suffix(&remove);
    row
}

fn edit_dialog(state: &Rc<State>, index: usize, current: &str, parent: &gtk::Button) {
    let dialog = adw::AlertDialog::builder()
        .heading(gettext("Change the mount point"))
        .close_response("cancel")
        .default_response("save")
        .build();
    dialog.add_responses(&[("cancel", &gettext("Cancel")), ("save", &gettext("Save"))]);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    let entry = gtk::Entry::builder()
        .text(glfos_ui_kit::gtk_text(current).as_ref())
        .activates_default(true)
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Mount point"))]);
    dialog.set_extra_child(Some(&entry));
    let state = Rc::clone(state);
    dialog.connect_response(None, move |_, response| {
        if response != "save" {
            return;
        }
        let result = state
            .backend
            .borrow_mut()
            .features_mut()
            .mounts
            .set_mount_point(index, entry.text().trim());
        match result {
            Ok(()) => {
                state.services.pending_changed();
                state.refresh();
            }
            Err(e) => state.services.toast(&gettext(&e.message)),
        }
    });
    dialog.present(Some(parent));
}

struct MountsGroup {
    state: Rc<State>,
}

impl FeatureGroup for MountsGroup {
    fn widget(&self) -> adw::PreferencesGroup {
        self.state.group.clone()
    }

    fn refresh(&self) {
        self.state.refresh();
    }
}
