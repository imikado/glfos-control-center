//! Nettoyage des textes avant GTK (BUG-QA-03-004).
//!
//! Une chaîne Rust peut contenir un octet NUL (fichier système corrompu,
//! sortie de commande). GTK et GLib attendent des chaînes C : passer un `\0`
//! intérieur à `set_label`, `title`, `markup_escape_text`… fait paniquer le
//! fil GTK (`GStrInteriorNulError`). Tout texte qui vient d'un fichier, d'une
//! commande ou d'un backend passe donc par [`gtk_text`] (ou [`markup`]) avant
//! d'être donné à GTK.

use std::borrow::Cow;

/// Le texte sans octet NUL ; ne copie que s'il y en a.
pub fn gtk_text(text: &str) -> Cow<'_, str> {
    if text.contains('\0') {
        Cow::Owned(text.replace('\0', ""))
    } else {
        Cow::Borrowed(text)
    }
}

/// Le texte nettoyé puis échappé pour le balisage Pango (titres et
/// sous-titres des lignes Adwaita).
pub fn markup(text: &str) -> String {
    gtk::glib::markup_escape_text(&gtk_text(text)).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nul_is_removed() {
        assert_eq!(gtk_text("a\0b"), "ab");
        assert_eq!(gtk_text("\0\0"), "");
        assert!(matches!(gtk_text("abc"), Cow::Borrowed("abc")));
    }

    #[test]
    fn markup_is_escaped_and_clean() {
        assert_eq!(markup("a\0<b>"), "a&lt;b&gt;");
    }
}
