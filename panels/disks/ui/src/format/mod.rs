//! Page de la fonctionnalité `format` (§4.8, §5.6) : formatage GPT + ext4
//! d'un disque entier, **action immédiate** avec confirmation explicite qui
//! affiche le modèle et la taille du disque.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_disks::format::domain::{
    check_disk_among, validate_label, DiskIdentity, FormatError, FormatRequest, MAX_LABEL_BYTES,
};
use glfos_panel_disks::Backend;
use glfos_panel_view::{ViewContext, ViewServices};
use glfos_ui_kit::marks;

use crate::shared::glib_escape;
use crate::shared::units::human_size;
use crate::FeatureGroup;

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(backend: &Rc<RefCell<Backend>>, ctx: &ViewContext) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Format a disk"))
        .description(marks::immediate_group_description())
        .build();
    let disks = adw::ComboRow::builder().title(gettext("Disk")).build();
    let label = adw::EntryRow::builder()
        .title(gettext("Label"))
        .max_length(MAX_LABEL_BYTES as i32)
        .build();
    let owners = adw::ComboRow::builder().title(gettext("Owner")).build();
    let button = gtk::Button::builder()
        .label(gettext("Format…"))
        .valign(gtk::Align::Center)
        .css_classes(["destructive-action"])
        .build();
    let action = adw::ActionRow::builder()
        .title(gettext("Erase the disk and create an ext4 partition"))
        .build();
    action.add_suffix(&marks::immediate_tag());
    action.add_suffix(&button);
    group.add(&disks);
    group.add(&label);
    group.add(&owners);
    group.add(&action);
    let state = Rc::new(State {
        backend: Rc::clone(backend),
        services: Rc::clone(&ctx.services),
        group,
        disks,
        label,
        owners,
        button: button.clone(),
        paths: RefCell::new(Vec::new()),
    });
    {
        let state = Rc::clone(&state);
        button.connect_clicked(move |b| state.confirm(b));
    }
    {
        let state = Rc::clone(&state);
        state
            .disks
            .clone()
            .connect_selected_notify(move |_| state.update_button());
    }
    Box::new(FormatGroup { state })
}

struct State {
    backend: Rc<RefCell<Backend>>,
    services: Rc<dyn ViewServices>,
    group: adw::PreferencesGroup,
    disks: adw::ComboRow,
    label: adw::EntryRow,
    owners: adw::ComboRow,
    button: gtk::Button,
    paths: RefCell<Vec<String>>,
}

impl State {
    fn selected(&self) -> Option<String> {
        self.paths
            .borrow()
            .get(self.disks.selected() as usize)
            .cloned()
    }

    /// Le bouton n'est actif que pour un disque libre et un propriétaire.
    fn update_button(&self) {
        let backend = self.backend.borrow();
        let ok = self
            .selected()
            .and_then(|p| {
                let inv = &backend.features().inventory;
                inv.disk(&p).map(|d| check_disk_among(d, inv.disks()))
            })
            .is_some_and(|r| r.is_ok())
            && !backend.features().format.owners().is_empty();
        self.button.set_sensitive(ok);
<<<<<<< HEAD
        let tip = self
            .selected()
            .and_then(|p| {
                backend
                    .features()
                    .inventory
                    .disk(&p)
                    .and_then(|d| check_disk(d).err())
            })
            .map(|r| gettext(r.message()));
        self.button
            .set_tooltip_text(tip.as_deref().map(glfos_ui_kit::gtk_text).as_deref());
=======
        let tip =
            self.selected()
                .and_then(|p| {
                    backend.features().inventory.disk(&p).and_then(|d| {
                        check_disk_among(d, backend.features().inventory.disks()).err()
                    })
                })
                .map(|r| gettext(r.message()));
        self.button.set_tooltip_text(tip.as_deref());
>>>>>>> impl-12
    }

    fn refresh(&self) {
        let backend = self.backend.borrow();
        let features = backend.features();
        let mut labels = Vec::new();
        let mut paths = Vec::new();
        for disk in features.inventory.disks() {
            let mut text = format!(
                "{} ({}, {})",
                disk.model.clone().unwrap_or_else(|| disk.path.clone()),
                disk.path,
                human_size(disk.size)
            );
            if let Err(reason) = check_disk_among(disk, features.inventory.disks()) {
                text = format!("{text} · {}", gettext(reason.message()));
            }
            labels.push(glfos_ui_kit::gtk_text(&text).into_owned());
            paths.push(disk.path.clone());
        }
        let strings: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.disks.set_model(Some(&gtk::StringList::new(&strings)));
        *self.paths.borrow_mut() = paths;
        let owners: Vec<_> = features
            .format
            .owners()
            .iter()
            .map(|o| glfos_ui_kit::gtk_text(&o.name))
            .collect();
        let names: Vec<&str> = owners.iter().map(|c| c.as_ref()).collect();
        self.owners.set_model(Some(&gtk::StringList::new(&names)));
        drop(backend);
        self.update_button();
    }

    fn request(&self) -> Option<(FormatRequest, String)> {
        let backend = self.backend.borrow();
        let features = backend.features();
        let disk = features.inventory.disk(&self.selected()?)?;
        let owner = features
            .format
            .owners()
            .get(self.owners.selected() as usize)?;
        let request = FormatRequest {
            device: disk.path.clone(),
            label: self.label.text().trim().to_owned(),
            owner_uid: owner.uid,
            owner_gid: owner.gid,
            identity: DiskIdentity::of(disk),
        };
        let name = format!(
            "{} ({}, {})",
            disk.model.clone().unwrap_or_else(|| disk.path.clone()),
            disk.path,
            human_size(disk.size)
        );
        Some((request, name))
    }

    fn confirm(self: &Rc<Self>, parent: &gtk::Button) {
        let Some((request, name)) = self.request() else {
            return;
        };
        if let Err(e) = validate_label(&request.label) {
            self.services.toast(&gettext(&e.message));
            return;
        }
        let dialog = adw::AlertDialog::builder()
            .heading(gettext("Erase this disk?"))
            .body(glib_escape(&format!(
                "{name}\n\n{}",
                gettext("All data on this disk will be permanently lost. This cannot be undone.")
            )))
            .body_use_markup(false)
            .close_response("cancel")
            .default_response("cancel")
            .build();
        dialog.add_responses(&[
            ("cancel", &gettext("Cancel")),
            ("format", &gettext("Erase and format")),
        ]);
        dialog.set_response_appearance("format", adw::ResponseAppearance::Destructive);
        let this = Rc::clone(self);
        dialog.connect_response(None, move |_, response| {
            if response == "format" {
                this.run(request.clone());
            }
        });
        dialog.present(Some(parent));
    }

    /// Formate hors du thread GTK, puis recharge l'inventaire.
    fn run(self: &Rc<Self>, request: FormatRequest) {
        let formatter = self.backend.borrow().features().format.formatter();
        self.button.set_sensitive(false);
        let this = Rc::clone(self);
        gtk::glib::spawn_future_local(async move {
            let outcome = gtk::gio::spawn_blocking(move || formatter.format(&request)).await;
            match outcome {
                Ok(Ok(())) => this.services.toast(&gettext("The disk was formatted")),
                Ok(Err(FormatError::Cancelled)) => this
                    .services
                    .toast(&gettext("Authorization was refused or cancelled")),
                Ok(Err(FormatError::Failed(message))) => this
                    .services
                    .show_error(&gettext("The disk could not be formatted"), &message),
                Err(_) => this
                    .services
                    .toast(&gettext("The formatting did not complete")),
            }
            this.services.request_reload();
        });
    }
}

struct FormatGroup {
    state: Rc<State>,
}

impl FeatureGroup for FormatGroup {
    fn widget(&self) -> adw::PreferencesGroup {
        self.state.group.clone()
    }

    fn refresh(&self) {
        self.state.refresh();
    }
}
