//! Partagé entre les pages (§4.8) : tailles lisibles, échappement du texte
//! venant du système.

pub(crate) mod units;

/// Les titres Adw interprètent le balisage Pango : les noms venant du
/// système (étiquettes, modèles) sont échappés.
pub(crate) fn glib_escape(text: &str) -> String {
    glfos_ui_kit::markup(text)
}
