//! Ce que les pages des fonctionnalités se partagent : les points d'extension
//! d'une ligne de compte. `lib.rs` assemble les pages (§4.8) : la page
//! `accounts` n'importe pas les internes de `groups` ni de `home`.

use std::cell::Cell;
use std::rc::Rc;

/// Contenu ajouté à la ligne dépliable d'un compte (les groupes).
pub(crate) trait RowExtension {
    /// Ajoute les widgets du compte à sa ligne.
    fn extend(&self, row: &adw::ExpanderRow, account: &str, updating: &Rc<Cell<bool>>);
    /// Oublie les widgets (les lignes vont être reconstruites).
    fn clear(&self);
    /// Met les widgets d'après le backend.
    fn refresh(&self);
}

/// Confirmation de suppression d'un compte (le dossier personnel) : `parent`,
/// compte, rappel après un choix.
pub(crate) type DeleteConfirm = Rc<dyn Fn(&gtk::Button, &str, Box<dyn Fn()>)>;
