//! Page d'ajout et de modification d'un partage local. Les mots de passe
//! restent en mémoire (`SecretString`), jamais dans un fichier (§5.5).

use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_network_shares::local::domain::{dedicated_problem, problems, Access, LocalShare};
use glfos_panel_network_shares::shared::SambaUser;
use glfos_ui_kit::push_page;
use secrecy::SecretString;

use super::Inner;
use crate::forms::{action_button, combo, error_label, form_page, show_error, spawn as glib_spawn};

struct Form {
    name: adw::EntryRow,
    path: adw::EntryRow,
    comment: adw::EntryRow,
    access: adw::ComboRow,
    users: Vec<(String, adw::SwitchRow)>,
    users_group: adw::PreferencesGroup,
    account: adw::EntryRow,
    password: adw::PasswordEntryRow,
    confirm: adw::PasswordEntryRow,
    account_group: adw::PreferencesGroup,
    read_only: adw::SwitchRow,
    owner: adw::EntryRow,
    error: gtk::Label,
    save: gtk::Button,
    /// Faux tant que rien n'est modifié : pas d'erreur rouge à l'ouverture.
    touched: std::cell::Cell<bool>,
}

impl Form {
    fn read(&self) -> LocalShare {
        let access = match self.access.selected() {
            0 => Access::Guest,
            1 => Access::Users {
                users: self
                    .users
                    .iter()
                    .filter(|(_, row)| row.is_active())
                    .map(|(name, _)| name.clone())
                    .collect(),
            },
            _ => match SambaUser::new(self.account.text().trim()) {
                Ok(account) => Access::Dedicated { account },
                // Nom invalide : `account_problem` le signale ; un accès neutre
                // évite le message « Choose at least one user » (BUG-QA-01-004).
                Err(_) => Access::Guest,
            },
        };
        let mut share = LocalShare::new(self.name.text().trim(), self.path.text().trim(), access);
        share.comment = self.comment.text().trim().to_owned();
        share.read_only = self.read_only.is_active();
        share.force_user = self.owner.text().trim().to_owned();
        share
    }

    /// Mot de passe saisi, vide : `None`.
    fn password(&self) -> Option<SecretString> {
        let text = self.password.text();
        (self.access.selected() == 2 && !text.is_empty())
            .then(|| SecretString::from(text.to_string()))
    }

    fn account_problem(&self) -> Option<&'static str> {
        if self.access.selected() != 2 {
            return None;
        }
        dedicated_problem(
            self.account.text().trim(),
            &self.password.text(),
            &self.confirm.text(),
        )
    }

    fn sync_visibility(&self) {
        let mode = self.access.selected();
        self.users_group.set_visible(mode == 1);
        self.account_group.set_visible(mode == 2);
    }

    fn validate(&self) {
        self.touched.set(true);
        self.refresh();
    }

    fn refresh(&self) {
        self.sync_visibility();
        let mut list = problems(&self.read());
        list.extend(self.account_problem());
        let shown = list.first().filter(|_| self.touched.get());
        show_error(&self.error, shown.map(|p| gettext(*p)).as_deref());
        self.save.set_sensitive(list.is_empty());
    }
}

pub(super) fn open(inner: &Rc<Inner>, index: Option<usize>) {
    let backend = inner.shared.backend.borrow();
    let base = index
        .and_then(|i| backend.features().local.items().get(i).cloned())
        .unwrap_or_else(|| LocalShare::new("", "", Access::Users { users: Vec::new() }));
    let directory = backend.directory().clone();
    drop(backend);

    let selected_users: Vec<String> = match &base.access {
        Access::Users { users } => users.clone(),
        _ => Vec::new(),
    };
    let mut user_names: Vec<String> = directory.users.iter().map(|(n, _)| n.clone()).collect();
    for name in &selected_users {
        if !user_names.contains(name) {
            user_names.push(name.clone());
        }
    }
    let users: Vec<(String, adw::SwitchRow)> = user_names
        .into_iter()
        .map(|name| {
            let row = adw::SwitchRow::builder()
                .title(glfos_ui_kit::gtk_text(&name).as_ref())
                .use_markup(false)
                .active(selected_users.contains(&name))
                .build();
            (name, row)
        })
        .collect();
    let users_group = adw::PreferencesGroup::builder()
        .title(gettext("Allowed users"))
        .description(gettext(
            "Each user needs a Samba password, set with the account's own settings",
        ))
        .build();
    for (_, row) in &users {
        users_group.add(row);
    }
    let account_group = adw::PreferencesGroup::builder()
        .title(gettext("Dedicated account"))
        .description(gettext(
            "A system account without login is created for this share. Leave the password empty to keep the current one",
        ))
        .build();

    let entry = |title: String, text: &str| {
        adw::EntryRow::builder()
            .title(glfos_ui_kit::gtk_text(&title).as_ref())
            .text(glfos_ui_kit::gtk_text(text).as_ref())
            .build()
    };
    let account_name = base.dedicated_account().map(|a| a.as_str()).unwrap_or("");
    let form = Rc::new(Form {
        name: entry(gettext("Share name"), &base.name),
        path: entry(gettext("Folder"), &base.path),
        comment: entry(gettext("Comment"), &base.comment),
        access: combo(
            &gettext("Who can connect"),
            &[
                gettext("Guest access"),
                gettext("Selected users"),
                gettext("Dedicated account"),
            ],
        ),
        users,
        users_group: users_group.clone(),
        account: entry(gettext("Account name"), account_name),
        password: adw::PasswordEntryRow::builder()
            .title(gettext("Password"))
            .build(),
        confirm: adw::PasswordEntryRow::builder()
            .title(gettext("Confirm the password"))
            .build(),
        account_group: account_group.clone(),
        read_only: adw::SwitchRow::builder()
            .title(gettext("Read only"))
            .active(base.read_only)
            .build(),
        owner: entry(
            gettext("Files are accessed as (Unix account)"),
            &base.force_user,
        ),
        error: error_label(),
        save: action_button(&gettext("Save")),
        touched: std::cell::Cell::new(false),
    });
    form.access.set_selected(match base.access {
        Access::Guest => 0,
        Access::Users { .. } => 1,
        Access::Dedicated { .. } => 2,
    });
    account_group.add(&form.account);
    account_group.add(&form.password);
    account_group.add(&form.confirm);

    // Propriétaire du dossier : proposé à la saisie du dossier.
    let main = adw::PreferencesGroup::new();
    for row in [&form.name, &form.path, &form.comment] {
        main.add(row);
    }
    main.add(&form.access);
    let rights = adw::PreferencesGroup::builder()
        .title(gettext("Rights"))
        .build();
    rights.add(&form.read_only);
    rights.add(&form.owner);

    {
        let form = Rc::clone(&form);
        let inner = Rc::clone(inner);
        form.clone().path.connect_changed(move |row| {
            if !form.owner.text().is_empty() {
                return;
            }
            let job = inner
                .shared
                .backend
                .borrow()
                .folder_owner_job(row.text().to_string());
            let form = Rc::clone(&form);
            glib_spawn(job, move |owner| {
                if let Some(owner) = owner {
                    if form.owner.text().is_empty() {
                        form.owner.set_text(&glfos_ui_kit::gtk_text(&owner));
                    }
                }
            });
        });
    }
    for row in [
        &form.name,
        &form.path,
        &form.comment,
        &form.account,
        &form.owner,
    ] {
        let form = Rc::clone(&form);
        row.connect_changed(move |_| form.validate());
    }
    for row in [&form.password, &form.confirm] {
        let form = Rc::clone(&form);
        row.connect_changed(move |_| form.validate());
    }
    {
        let form2 = Rc::clone(&form);
        form.access
            .connect_selected_notify(move |_| form2.validate());
    }
    for (_, row) in &form.users {
        let form = Rc::clone(&form);
        row.connect_active_notify(move |_| form.validate());
    }
    form.refresh();

    {
        let inner = Rc::clone(inner);
        let form2 = Rc::clone(&form);
        form.save.connect_clicked(move |_| {
            let share = form2.read();
            let password = form2.password();
            let result = {
                let mut backend = inner.shared.backend.borrow_mut();
                let local = &mut backend.features_mut().local;
                match index {
                    Some(i) => local.update(i, share, password),
                    None => local.add(share, password).map(|_| ()),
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

    let page = form_page(
        &[&main, &users_group, &account_group, &rights],
        &form.error,
        &form.save,
    );
    let title = if index.is_some() {
        gettext("Edit the shared folder")
    } else {
        gettext("Share a folder")
    };
    push_page(&inner.shared.ctx.navigation, &title, &page);
}
