//! Page de la fonctionnalité `credentials` (§4.8) : création d'un fichier
//! d'identifiants cifs. Réglage **immédiat** (hors modifications en attente,
//! §5.6) : le helper l'écrit après authentification.

use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_network_shares::credentials::domain::{
    name_problem, CredentialsError, CredentialsRequest,
};
use glfos_ui_kit::push_page;
use secrecy::SecretString;

use crate::forms::spawn as glib_spawn;
use crate::forms::{action_button, add_button, error_label, form_page, show_error};
use crate::{FeatureGroup, Shared};

pub(crate) fn group(shared: &Shared) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Credentials files"))
        .description(gettext(
            "Stored in /etc/samba/credentials, readable by root only. Created immediately, after authentication",
        ))
        .build();
    let add = add_button(&gettext("Create a credentials file"));
    group.set_header_suffix(Some(&add));
    let shared = shared.clone();
    add.connect_clicked(move |_| open(&shared));
    Box::new(CredentialsGroup { group })
}

struct CredentialsGroup {
    group: adw::PreferencesGroup,
}

impl FeatureGroup for CredentialsGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {}
}

fn open(shared: &Shared) {
    let name = adw::EntryRow::builder().title(gettext("File name")).build();
    let user = adw::EntryRow::builder().title(gettext("User name")).build();
    let domain = adw::EntryRow::builder()
        .title(gettext("Domain (optional)"))
        .build();
    let password = adw::PasswordEntryRow::builder()
        .title(gettext("Password"))
        .build();
    let error = error_label();
    let save = action_button(&gettext("Create"));
    let group = adw::PreferencesGroup::new();
    for row in [&name, &user, &domain] {
        group.add(row);
    }
    group.add(&password);

    let request = {
        let (name, user, domain, password) =
            (name.clone(), user.clone(), domain.clone(), password.clone());
        Rc::new(move || CredentialsRequest {
            name: name.text().trim().to_owned(),
            username: user.text().trim().to_owned(),
            domain: domain.text().trim().to_owned(),
            password: SecretString::from(password.text().to_string()),
        })
    };
    let validate = {
        let (request, error, save, name) = (
            Rc::clone(&request),
            error.clone(),
            save.clone(),
            name.clone(),
        );
        Rc::new(move || {
            let request = request();
            let problems = request.problems();
            // Le nom vide ne s'affiche pas comme une erreur avant la saisie.
            let shown = if name.text().is_empty() && name_problem("").is_some() {
                None
            } else {
                problems.first().copied()
            };
            show_error(&error, shown.map(gettext).as_deref());
            save.set_sensitive(problems.is_empty());
        })
    };
    for row in [&name, &user, &domain] {
        let validate = Rc::clone(&validate);
        row.connect_changed(move |_| validate());
    }
    {
        let validate = Rc::clone(&validate);
        password.connect_changed(move |_| validate());
    }
    validate();

    {
        let shared = shared.clone();
        let request = Rc::clone(&request);
        let error = error.clone();
        save.connect_clicked(move |button| {
            let request = request();
            let file = request.name.clone();
            let job = shared.backend.borrow().write_credentials_job(request);
            button.set_sensitive(false);
            let shared = shared.clone();
            let error = error.clone();
            let button = button.clone();
            glib_spawn(job, move |result| match result {
                Ok(_) => {
                    shared.backend.borrow_mut().credentials_written(&file);
                    shared
                        .ctx
                        .services
                        .toast(&gettext("The credentials file has been created"));
                    shared.ctx.navigation.pop();
                    shared.changed();
                }
                Err(e) => {
                    button.set_sensitive(true);
                    let message = match e {
                        CredentialsError::Cancelled => gettext("Authentication cancelled"),
                        CredentialsError::Failed(detail) => detail,
                    };
                    show_error(&error, Some(&message));
                }
            });
        });
    }
    let page = form_page(&[&group], &error, &save);
    push_page(&shared.ctx.navigation, &gettext("Credentials file"), &page);
}
