//! Page d'ajout et de modification d'un partage distant (poussée dans la
//! navigation, §3.1). Validation en direct avec le domaine de `core`.

use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_network_shares::remote::domain::{problems, MountBehavior, RemoteShare};
use glfos_panel_network_shares::shared::CREDENTIALS_DIR;
use glfos_ui_kit::push_page;

use super::Inner;
use crate::forms::{action_button, combo, error_label, form_page, show_error};

struct Form {
    label: adw::EntryRow,
    mount: adw::EntryRow,
    address: adw::EntryRow,
    credentials: adw::ComboRow,
    uid: adw::ComboRow,
    gid: adw::ComboRow,
    behavior: adw::ComboRow,
    idle: adw::EntryRow,
    device: adw::EntryRow,
    mount_timeout: adw::EntryRow,
    desktop: adw::SwitchRow,
    error: gtk::Label,
    save: gtk::Button,
    /// Chemins des fichiers d'identifiants, dans l'ordre de la liste.
    credential_paths: Vec<String>,
    uids: Vec<u32>,
    gids: Vec<u32>,
    base: RemoteShare,
}

fn id_choices(items: &[(String, u32)], current: Option<u32>) -> (Vec<String>, Vec<u32>) {
    let mut names = vec![gettext("Default")];
    let mut ids = Vec::new();
    for (name, id) in items {
        names.push(format!("{name} ({id})"));
        ids.push(*id);
    }
    if let Some(id) = current {
        if !ids.contains(&id) {
            names.push(id.to_string());
            ids.push(id);
        }
    }
    (names, ids)
}

fn selected_id(row: &adw::ComboRow, ids: &[u32]) -> Option<u32> {
    match row.selected() {
        0 => None,
        n => ids.get(n as usize - 1).copied(),
    }
}

impl Form {
    fn read(&self) -> RemoteShare {
        let mut share = self.base.clone();
        share.label = self.label.text().trim().to_owned();
        share.mount_path = self.mount.text().trim().to_owned();
        share.address = self.address.text().trim().to_owned();
        share.credentials = match self.credentials.selected() {
            0 => String::new(),
            n => self
                .credential_paths
                .get(n as usize - 1)
                .cloned()
                .unwrap_or_default(),
        };
        share.uid = selected_id(&self.uid, &self.uids);
        share.gid = selected_id(&self.gid, &self.gids);
        share.behavior = if self.behavior.selected() == 0 {
            MountBehavior::OnAccess
        } else {
            MountBehavior::Boot
        };
        share.idle_timeout = self.idle.text().trim().to_owned();
        share.device_timeout = self.device.text().trim().to_owned();
        share.mount_timeout = self.mount_timeout.text().trim().to_owned();
        share.show_on_desktop = self.desktop.is_active();
        share
    }

    fn validate(&self) {
        let list = problems(&self.read());
        show_error(&self.error, list.first().map(|p| gettext(*p)).as_deref());
        self.save.set_sensitive(list.is_empty());
    }
}

/// Ouvre la page ; `index` : partage à modifier, `None` : nouveau.
pub(super) fn open(inner: &Rc<Inner>, index: Option<usize>) {
    let backend = inner.shared.backend.borrow();
    let existing = index.and_then(|i| backend.features().remote.items().get(i).cloned());
    let base = existing.clone().unwrap_or_else(|| {
        let mut s = RemoteShare::new("", "", "");
        s.behavior = MountBehavior::OnAccess;
        s
    });
    let directory = backend.directory().clone();
    let mut paths: Vec<String> = backend
        .features()
        .credentials
        .files()
        .iter()
        .map(|name| format!("{CREDENTIALS_DIR}/{name}"))
        .collect();
    drop(backend);
    if !base.credentials.is_empty() && !paths.contains(&base.credentials) {
        paths.push(base.credentials.clone());
    }
    let mut cred_names = vec![gettext("None")];
    cred_names.extend(paths.iter().cloned());
    let (uid_names, uids) = id_choices(&directory.users, base.uid);
    let (gid_names, gids) = id_choices(&directory.groups, base.gid);

    let entry = |title: String, text: &str| {
        adw::EntryRow::builder()
            .title(glfos_ui_kit::gtk_text(&title).as_ref())
            .text(glfos_ui_kit::gtk_text(text).as_ref())
            .build()
    };
    let form = Rc::new(Form {
        label: entry(gettext("Bookmark name"), &base.label),
        mount: entry(gettext("Mount path"), &base.mount_path),
        address: entry(gettext("Remote address (//server/share)"), &base.address),
        credentials: combo(&gettext("Credentials file"), &cred_names),
        uid: combo(&gettext("Owner of the files"), &uid_names),
        gid: combo(&gettext("Group of the files"), &gid_names),
        behavior: combo(
            &gettext("Mount"),
            &[gettext("On access"), gettext("At boot")],
        ),
        idle: entry(gettext("Idle timeout (seconds)"), &base.idle_timeout),
        device: entry(gettext("Device timeout"), &base.device_timeout),
        mount_timeout: entry(gettext("Mount timeout"), &base.mount_timeout),
        desktop: adw::SwitchRow::builder()
            .title(gettext("Show on desktop"))
            .active(base.show_on_desktop)
            .build(),
        error: error_label(),
        save: action_button(&gettext("Save")),
        credential_paths: paths.clone(),
        uids: uids.clone(),
        gids: gids.clone(),
        base: base.clone(),
    });
    if let Some(pos) = paths.iter().position(|p| *p == base.credentials) {
        form.credentials.set_selected(pos as u32 + 1);
    }
    if let Some(id) = base.uid {
        form.uid.set_selected(
            uids.iter()
                .position(|u| *u == id)
                .map_or(0, |p| p as u32 + 1),
        );
    }
    if let Some(id) = base.gid {
        form.gid.set_selected(
            gids.iter()
                .position(|u| *u == id)
                .map_or(0, |p| p as u32 + 1),
        );
    }
    form.behavior
        .set_selected(u32::from(base.behavior == MountBehavior::Boot));

    // Parcourir le réseau.
    let browse = gtk::Button::builder()
        .icon_name("network-workgroup-symbolic")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .tooltip_text(gettext("Browse the network"))
        .build();
    browse.update_property(&[gtk::accessible::Property::Label(&gettext(
        "Browse the network",
    ))]);
    form.address.add_suffix(&browse);
    {
        let inner = Rc::clone(inner);
        let form = Rc::clone(&form);
        browse.connect_clicked(move |_| {
            let form = Rc::clone(&form);
            let credentials = form.read().credentials;
            crate::shared::pick(&inner.shared, credentials, move |address, name| {
                form.address.set_text(&glfos_ui_kit::gtk_text(&address));
                if form.label.text().is_empty() {
                    form.label.set_text(&glfos_ui_kit::gtk_text(&name));
                }
            });
        });
    }

    let main = adw::PreferencesGroup::new();
    for row in [&form.label, &form.mount, &form.address] {
        main.add(row);
    }
    let access = adw::PreferencesGroup::builder()
        .title(gettext("Access"))
        .build();
    access.add(&form.credentials);
    access.add(&form.uid);
    access.add(&form.gid);
    let options = adw::PreferencesGroup::builder()
        .title(gettext("Options"))
        .build();
    options.add(&form.behavior);
    options.add(&form.idle);
    options.add(&form.device);
    options.add(&form.mount_timeout);
    options.add(&form.desktop);

    for row in [
        &form.label,
        &form.mount,
        &form.address,
        &form.idle,
        &form.device,
        &form.mount_timeout,
    ] {
        let form = Rc::clone(&form);
        row.connect_changed(move |_| form.validate());
    }
    for row in [&form.credentials, &form.uid, &form.gid, &form.behavior] {
        let form = Rc::clone(&form);
        row.connect_selected_notify(move |_| form.validate());
    }
    form.validate();

    {
        let inner = Rc::clone(inner);
        let form2 = Rc::clone(&form);
        form.save.connect_clicked(move |_| {
            let share = form2.read();
            let result = {
                let mut backend = inner.shared.backend.borrow_mut();
                let remote = &mut backend.features_mut().remote;
                match index {
                    Some(i) => remote.update(i, share),
                    None => remote.add(share).map(|_| ()),
                }
            };
            match result {
                Ok(()) => {
                    inner.shared.ctx.navigation.pop();
                    inner.shared.changed();
                }
                Err(error) => show_error(&form2.error, Some(&gettext(&error.message))),
            }
        });
    }

    let page = form_page(&[&main, &access, &options], &form.error, &form.save);
    let title = if index.is_some() {
        gettext("Edit the remote share")
    } else {
        gettext("Add a remote share")
    };
    push_page(&inner.shared.ctx.navigation, &title, &page);
}
