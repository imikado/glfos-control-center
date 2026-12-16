//! Lignes de formulaire avec validation en direct (spec §7 : « validation en
//! direct avec message sous la ligne »).
//!
//! Une `AdwEntryRow` n'a pas de sous-titre : le message d'erreur est un
//! libellé placé sous la liste, révélé quand la saisie est invalide. L'erreur
//! est portée par le texte, une icône et la description accessible, pas
//! seulement par la couleur (§7).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

type Validator = dyn Fn(&str) -> Result<(), String>;
type Callbacks = RefCell<Vec<Box<dyn Fn(&str, bool)>>>;

/// Ce que le rappel de la ligne utilise : rien qui référence la ligne ou son
/// conteneur, pour ne pas créer de cycle de références.
struct Parts {
    icon: gtk::Image,
    message: gtk::Label,
    revealer: gtk::Revealer,
    validator: Box<Validator>,
    on_change: Callbacks,
    /// Vrai pendant [`ValidatedEntryRow::set_text`] : pas de rappel.
    silent: Cell<bool>,
}

impl Parts {
    /// Valide `text` et met à jour l'affichage ; renvoie vrai si valide.
    fn check(&self, row: &adw::EntryRow, text: &str) -> bool {
        match (self.validator)(text) {
            Ok(()) => {
                row.remove_css_class("error");
                self.icon.set_visible(false);
                self.revealer.set_reveal_child(false);
                row.upcast_ref::<gtk::Widget>()
                    .update_property(&[gtk::accessible::Property::Description("")]);
                row.upcast_ref::<gtk::Widget>()
                    .update_state(&[gtk::accessible::State::Invalid(
                        gtk::AccessibleInvalidState::False,
                    )]);
                true
            }
            Err(message) => {
                row.add_css_class("error");
                self.icon.set_visible(true);
                self.icon
                    .set_tooltip_text(Some(&crate::text::gtk_text(&message)));
                self.message.set_label(&crate::text::gtk_text(&message));
                self.revealer.set_reveal_child(true);
                row.upcast_ref::<gtk::Widget>().update_property(&[
                    gtk::accessible::Property::Description(&crate::text::gtk_text(&message)),
                ]);
                row.upcast_ref::<gtk::Widget>()
                    .update_state(&[gtk::accessible::State::Invalid(
                        gtk::AccessibleInvalidState::True,
                    )]);
                false
            }
        }
    }
}

/// Ligne de saisie validée à chaque frappe.
///
/// ```ignore
/// let row = ValidatedEntryRow::new(&gettext("Message"), |text| {
///     validate_message(text).map_err(|e| e.message)
/// });
/// row.connect_changed(move |text, _valid| backend.borrow_mut().set_message(text));
/// group.add(row.widget());
/// ```
#[derive(Clone)]
pub struct ValidatedEntryRow {
    container: gtk::Box,
    row: adw::EntryRow,
    parts: Rc<Parts>,
}

impl ValidatedEntryRow {
    /// Crée la ligne ; `validator` renvoie le message d'erreur, déjà traduit.
    pub fn new(title: &str, validator: impl Fn(&str) -> Result<(), String> + 'static) -> Self {
        let row = adw::EntryRow::builder()
            .title(crate::text::gtk_text(title))
            .build();
        let icon = gtk::Image::builder()
            .icon_name("dialog-warning-symbolic")
            .visible(false)
            .build();
        icon.add_css_class("error");
        row.add_suffix(&icon);
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        list.append(&row);
        let message = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .margin_start(12)
            .margin_top(6)
            .css_classes(["error", "caption"])
            .build();
        let revealer = gtk::Revealer::builder().child(&message).build();
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.append(&list);
        container.append(&revealer);

        let parts = Rc::new(Parts {
            icon,
            message,
            revealer,
            validator: Box::new(validator),
            on_change: RefCell::new(Vec::new()),
            silent: Cell::new(false),
        });
        {
            let parts = parts.clone();
            row.connect_changed(move |row| {
                let text = row.text().to_string();
                let valid = parts.check(row, &text);
                if !parts.silent.get() {
                    for callback in parts.on_change.borrow().iter() {
                        callback(&text, valid);
                    }
                }
            });
        }
        ValidatedEntryRow {
            container,
            row,
            parts,
        }
    }

    /// Appelé à chaque modification par l'utilisateur, avec le texte et sa
    /// validité (le panneau transmet le texte au backend dans les deux cas :
    /// c'est `validate()` qui bloque l'application, §3.3).
    pub fn connect_changed(&self, callback: impl Fn(&str, bool) + 'static) {
        self.parts.on_change.borrow_mut().push(Box::new(callback));
    }

    /// Change le texte sans déclencher les rappels (rafraîchissement depuis
    /// le backend), en revalidant l'affichage.
    pub fn set_text(&self, text: &str) {
        let text = &*crate::text::gtk_text(text);
        if self.row.text() == text {
            self.parts.check(&self.row, text);
            return;
        }
        self.parts.silent.set(true);
        self.row.set_text(text);
        self.parts.silent.set(false);
    }

    /// Texte courant.
    pub fn text(&self) -> String {
        self.row.text().to_string()
    }

    /// Vrai si le texte courant est valide.
    pub fn is_valid(&self) -> bool {
        (self.parts.validator)(&self.text()).is_ok()
    }

    /// La ligne elle-même (pour régler la sensibilité, le type de saisie…).
    pub fn row(&self) -> &adw::EntryRow {
        &self.row
    }

    /// Widget à placer dans la page (liste à une ligne + message).
    pub fn widget(&self) -> &gtk::Box {
        &self.container
    }
}
