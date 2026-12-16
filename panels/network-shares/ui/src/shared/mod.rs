//! Dialogue partagé « parcourir le réseau » (fonctionnalité `discovery`, §4.8), utilisé par `remote` : parcourir le réseau pour
//! trouver un serveur Samba puis l'un de ses partages. Les tâches (mDNS,
//! `smbclient -L`) tournent hors du thread GTK ; le mot de passe saisi ne sert
//! qu'à lister et n'est jamais conservé.

use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_network_shares::discovery::domain::{build_remote_address, ListError, SambaHost};
use secrecy::SecretString;

use crate::forms::spawn as glib_spawn;
use crate::Shared;

fn describe(error: &ListError) -> String {
    match error {
        ListError::AccessDenied => gettext("Access denied: enter a user name and a password"),
        ListError::Unreachable => gettext("The server cannot be reached"),
        ListError::Timeout => gettext("The server did not answer in time"),
        ListError::Unavailable(detail) | ListError::Failed(detail) => detail.clone(),
    }
}

/// Ouvre la fenêtre de recherche ; `chosen(adresse, nom)` à la sélection d'un
/// partage. `credentials` : fichier d'identifiants déjà choisi (peut être vide).
pub(crate) fn pick(
    shared: &Shared,
    credentials: String,
    chosen: impl Fn(String, String) + 'static,
) {
    let dialog = adw::Dialog::builder()
        .title(gettext("Browse the network"))
        .content_width(460)
        .content_height(520)
        .build();
    let hosts = adw::PreferencesGroup::builder()
        .title(gettext("Servers"))
        .build();
    let shares = adw::PreferencesGroup::builder()
        .title(gettext("Shares"))
        .visible(false)
        .build();
    let user = adw::EntryRow::builder()
        .title(gettext("User name (optional)"))
        .build();
    let password = adw::PasswordEntryRow::builder()
        .title(gettext("Password (optional)"))
        .build();
    let auth = adw::PreferencesGroup::new();
    auth.add(&user);
    auth.add(&password);
    let status = gtk::Label::builder().xalign(0.0).wrap(true).build();
    let spinner = gtk::Spinner::new();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content.append(&spinner);
    content.append(&status);
    content.append(&hosts);
    content.append(&auth);
    content.append(&shares);
    let scroll = gtk::ScrolledWindow::builder().child(&content).build();
    let header = adw::HeaderBar::new();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&scroll));
    dialog.set_child(Some(&view));

    let chosen = Rc::new(chosen);
    let host_rows: Rc<std::cell::RefCell<Vec<gtk::Widget>>> = Rc::default();
    let share_rows: Rc<std::cell::RefCell<Vec<gtk::Widget>>> = Rc::default();

    let list_host = {
        let shared = shared.clone();
        let (shares, status, spinner, user, password) = (
            shares.clone(),
            status.clone(),
            spinner.clone(),
            user.clone(),
            password.clone(),
        );
        let (dialog, chosen, share_rows) =
            (dialog.clone(), Rc::clone(&chosen), Rc::clone(&share_rows));
        Rc::new(move |host: SambaHost| {
            for row in share_rows.borrow_mut().drain(..) {
                shares.remove(&row);
            }
            status.set_label("");
            spinner.start();
            let job = shared.backend.borrow().list_shares_job(
                host.address.clone(),
                user.text().trim().to_owned(),
                SecretString::from(password.text().to_string()),
                credentials.clone(),
            );
            let (shares, status, spinner) = (shares.clone(), status.clone(), spinner.clone());
            let (dialog, chosen, share_rows) =
                (dialog.clone(), Rc::clone(&chosen), Rc::clone(&share_rows));
            glib_spawn(job, move |result| {
                spinner.stop();
                match result {
                    Ok(names) => {
                        shares.set_visible(true);
                        if names.is_empty() {
                            status.set_label(&gettext("No share found on this server"));
                        }
                        for name in names {
                            let row = adw::ActionRow::builder()
                                .title(glfos_ui_kit::gtk_text(&name).as_ref())
                                .use_markup(false)
                                .activatable(true)
                                .build();
                            let address = build_remote_address(&host.address, &name);
                            let (dialog, chosen) = (dialog.clone(), Rc::clone(&chosen));
                            let label = name.clone();
                            row.connect_activated(move |_| {
                                chosen(address.clone(), label.clone());
                                dialog.close();
                            });
                            shares.add(&row);
                            share_rows.borrow_mut().push(row.upcast());
                        }
                    }
                    Err(error) => status.set_label(&glfos_ui_kit::gtk_text(&describe(&error))),
                }
            });
        })
    };

    spinner.start();
    let job = shared.backend.borrow().discover_job();
    {
        let (hosts, status, spinner) = (hosts.clone(), status.clone(), spinner.clone());
        glib_spawn(job, move |result| {
            spinner.stop();
            match result {
                Ok(found) => {
                    if found.is_empty() {
                        status.set_label(&gettext("No server found. Is the network reachable?"));
                    }
                    for host in found {
                        let row = adw::ActionRow::builder()
                            .title(glfos_ui_kit::gtk_text(&host.name).as_ref())
                            .subtitle(glfos_ui_kit::gtk_text(&host.address).as_ref())
                            .use_markup(false)
                            .activatable(true)
                            .build();
                        let list_host = Rc::clone(&list_host);
                        row.connect_activated(move |_| list_host(host.clone()));
                        hosts.add(&row);
                        host_rows.borrow_mut().push(row.upcast());
                    }
                }
                Err(error) => status.set_label(&glfos_ui_kit::gtk_text(&describe(&error))),
            }
        });
    }
    dialog.present(Some(&shared.ctx.navigation));
}
