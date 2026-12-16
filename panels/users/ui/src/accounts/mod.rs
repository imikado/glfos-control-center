//! Page de la fonctionnalité `accounts` (§4.8) : liste des comptes humains,
//! création (dialogue) et suppression. Chaque compte est une ligne dépliable
//! qui porte ses groupes (`groups`) ; les changements sont **différés**.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;
use glfos_panel_users::accounts::domain::{AccountKind, AccountRow, CreateError};
use glfos_panel_users::Backend;
use glfos_panel_view::ViewContext;
use glfos_ui_kit::form::ValidatedEntryRow;
use secrecy::SecretString;

use crate::shared::{DeleteConfirm, RowExtension};
use crate::FeatureGroup;

/// Construit le groupe de lignes de la fonctionnalité.
pub(crate) fn group(
    backend: &Rc<RefCell<Backend>>,
    ctx: &ViewContext,
    extension: Rc<dyn RowExtension>,
    confirm: DeleteConfirm,
) -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Accounts"))
        .description(gettext(
            "Accounts created here can be deleted. The account you are using and the accounts of the system configuration keep their place; only their groups can be completed.",
        ))
        .build();
    let add = gtk::Button::builder()
        .label(gettext("Add an account"))
        .valign(gtk::Align::Center)
        .css_classes(["suggested-action"])
        .build();
    group.set_header_suffix(Some(&add));
    let this = Rc::new(Accounts {
        backend: Rc::clone(backend),
        ctx: ctx.clone(),
        group,
        extension,
        confirm,
        rows: RefCell::new(Vec::new()),
        signature: RefCell::new(Vec::new()),
        updating: Rc::new(Cell::new(false)),
    });
    {
        let this = Rc::clone(&this);
        add.connect_clicked(move |button| this.add_dialog(button));
    }
    Box::new(AccountsGroup(this))
}

struct Accounts {
    backend: Rc<RefCell<Backend>>,
    ctx: ViewContext,
    group: adw::PreferencesGroup,
    extension: Rc<dyn RowExtension>,
    confirm: DeleteConfirm,
    rows: RefCell<Vec<adw::ExpanderRow>>,
    /// Comptes et natures affichés : la liste n'est reconstruite que si elle change.
    signature: RefCell<Vec<(String, String, bool, u8)>>,
    /// Vrai pendant `refresh()` : les signaux des widgets sont ignorés.
    updating: Rc<Cell<bool>>,
}

fn kind_code(kind: AccountKind) -> u8 {
    match kind {
        AccountKind::Managed => 0,
        AccountKind::Installed => 1,
        AccountKind::Foreign => 2,
        AccountKind::New => 3,
        AccountKind::Deleted => 4,
    }
}

fn kind_label(kind: AccountKind) -> String {
    match kind {
        AccountKind::Managed => gettext("Created here"),
        AccountKind::Installed => gettext("System configuration"),
        AccountKind::Foreign => gettext("Locked: outside the configuration"),
        AccountKind::New => gettext("To be created"),
        AccountKind::Deleted => gettext("To be deleted"),
    }
}

impl Accounts {
    fn signature(&self) -> Vec<(String, String, bool, u8)> {
        self.backend
            .borrow()
            .features()
            .accounts
            .rows()
            .into_iter()
            .map(|r| (r.name, r.description, r.admin, kind_code(r.kind)))
            .collect()
    }

    fn refresh(self: &Rc<Self>) {
        self.updating.set(true);
        let signature = self.signature();
        if *self.signature.borrow() != signature {
            self.rebuild();
            *self.signature.borrow_mut() = signature;
        }
        self.extension.refresh();
        self.updating.set(false);
    }

    fn rebuild(self: &Rc<Self>) {
        for row in self.rows.borrow_mut().drain(..) {
            self.group.remove(&row);
        }
        self.extension.clear();
        let rows = self.backend.borrow().features().accounts.rows();
        for account in rows {
            let row = self.account_row(&account);
            self.group.add(&row);
            self.rows.borrow_mut().push(row);
        }
    }

    fn account_row(self: &Rc<Self>, account: &AccountRow) -> adw::ExpanderRow {
        let subtitle = if account.description.is_empty() {
            kind_label(account.kind)
        } else {
            format!("{} — {}", account.description, kind_label(account.kind))
        };
        let row = adw::ExpanderRow::builder()
            .title(glfos_ui_kit::gtk_text(&account.name).as_ref())
            .subtitle(glfos_ui_kit::gtk_text(&subtitle).as_ref())
            .use_markup(false)
            .build();
        if account.admin {
            let tag = gtk::Label::builder()
                .label(gettext("Administrator"))
                .css_classes(["caption", "dim-label"])
                .valign(gtk::Align::Center)
                .build();
            row.add_suffix(&tag);
        }
        let name = account.name.clone();
        if account.kind != AccountKind::Deleted {
            self.extension.extend(&row, &name, &self.updating);
        }
        self.action_row(&row, account);
        row
    }

    /// Dernière ligne du compte : supprimer, annuler la création ou la suppression.
    fn action_row(self: &Rc<Self>, row: &adw::ExpanderRow, account: &AccountRow) {
        let name = account.name.clone();
        let (label, destructive) = match account.kind {
            AccountKind::Managed => (gettext("Delete this account"), true),
            AccountKind::New => (gettext("Cancel the creation"), false),
            AccountKind::Deleted => (gettext("Keep this account"), false),
            AccountKind::Installed | AccountKind::Foreign => return,
        };
        let button = gtk::Button::builder()
            .label(glfos_ui_kit::gtk_text(&label).as_ref())
            .valign(gtk::Align::Center)
            .css_classes([if destructive {
                "destructive-action"
            } else {
                "flat"
            }])
            .build();
        let action = adw::ActionRow::builder()
            .title(glfos_ui_kit::gtk_text(&label).as_ref())
            .build();
        action.add_suffix(&button);
        row.add_row(&action);
        let this = Rc::clone(self);
        let kind = account.kind;
        button.connect_clicked(move |button| match kind {
            AccountKind::Managed => {
                let that = Rc::clone(&this);
                (this.confirm)(button, &name, Box::new(move || that.refresh()));
            }
            AccountKind::New => {
                this.backend.borrow_mut().cancel_account_creation(&name);
                this.ctx.services.pending_changed();
                this.refresh();
            }
            _ => {
                this.backend.borrow_mut().keep_account(&name);
                this.ctx.services.pending_changed();
                this.refresh();
            }
        });
    }

    /// Dialogue de création d'un compte.
    fn add_dialog(self: &Rc<Self>, parent: &gtk::Button) {
        let dialog = adw::Dialog::builder()
            .title(gettext("Add an account"))
            .content_width(440)
            .build();
        let name = {
            let backend = Rc::clone(&self.backend);
            ValidatedEntryRow::new(&gettext("Account name"), move |text| {
                match backend.borrow().features().accounts.name_problem(text) {
                    None => Ok(()),
                    Some(problem) => Err(gettext(problem.message())),
                }
            })
        };
        let full_name = adw::EntryRow::builder()
            .title(gettext("Full name (optional)"))
            .build();
        let admin = adw::SwitchRow::builder()
            .title(gettext("Administrator"))
            .subtitle(gettext("Can change the system settings"))
            .build();
        let password = adw::PasswordEntryRow::builder()
            .title(gettext("Password"))
            .build();
        let confirm = adw::PasswordEntryRow::builder()
            .title(gettext("Confirm the password"))
            .build();
        let error = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["error", "caption"])
            .build();
        let create = gtk::Button::builder()
            .label(gettext("Add"))
            .css_classes(["suggested-action"])
            .sensitive(false)
            .build();

        let form = adw::PreferencesGroup::new();
        form.add(&full_name);
        form.add(&admin);
        form.add(&password);
        form.add(&confirm);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        content.append(name.widget());
        content.append(&form);
        content.append(&error);
        content.append(&create);
        let header = adw::HeaderBar::new();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .child(&content)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .build(),
        ));
        dialog.set_child(Some(&view));

        // Le bouton n'est actif que si tout est valide ; le texte du mot de
        // passe n'est lu que pour cette vérification et pour la création.
        let check = {
            let (this, name, password, confirm, error, create) = (
                Rc::clone(self),
                name.clone(),
                password.clone(),
                confirm.clone(),
                error.clone(),
                create.clone(),
            );
            Rc::new(move || {
                let pw = password.text();
                let problem = this
                    .backend
                    .borrow()
                    .features()
                    .accounts
                    .password_problem(&pw);
                let message = if pw.is_empty() {
                    None
                } else if let Some(problem) = problem {
                    Some(gettext(problem.message()))
                } else if pw != confirm.text() && !confirm.text().is_empty() {
                    Some(gettext("The two passwords are different"))
                } else {
                    None
                };
                error.set_label(&glfos_ui_kit::gtk_text(message.as_deref().unwrap_or("")));
                create.set_sensitive(
                    name.is_valid()
                        && !name.text().is_empty()
                        && problem.is_none()
                        && pw == confirm.text(),
                );
            })
        };
        {
            let check = Rc::clone(&check);
            name.connect_changed(move |_, _| check());
        }
        for entry in [&password, &confirm] {
            let check = Rc::clone(&check);
            entry.connect_changed(move |_| check());
        }
        {
            let this = Rc::clone(self);
            let dialog = dialog.clone();
            create.connect_clicked(move |_| {
                let secret = SecretString::from(password.text().to_string());
                let result = this.backend.borrow_mut().create_account(
                    &name.text(),
                    full_name.text().trim(),
                    admin.is_active(),
                    secret,
                );
                match result {
                    Ok(()) => {
                        // Le champ ne garde pas le mot de passe après la création.
                        password.set_text("");
                        confirm.set_text("");
                        this.ctx.services.pending_changed();
                        this.refresh();
                        dialog.close();
                    }
                    Err(CreateError::Name(problem)) => error.set_label(&gettext(problem.message())),
                    Err(CreateError::Password(problem)) => {
                        error.set_label(&gettext(problem.message()));
                    }
                    Err(CreateError::Description) => {
                        error.set_label(&gettext("The full name contains a forbidden character"));
                    }
                }
            });
        }
        dialog.present(Some(parent));
    }
}

struct AccountsGroup(Rc<Accounts>);

impl FeatureGroup for AccountsGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.0.group.clone()]
    }

    fn refresh(&self) {
        self.0.refresh();
    }
}
