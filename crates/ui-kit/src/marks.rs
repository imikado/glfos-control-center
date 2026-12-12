//! Marques qui distinguent les réglages immédiats des réglages différés
//! (spec §3.3 : « réglage immédiat sans bouton Appliquer, réglage différé
//! marqué « en attente » »).
//!
//! Le texte porte l'information ; l'icône et le style ne font que l'appuyer (§7).

use adw::prelude::*;
use gettextrs::gettext;

/// Étiquette « Applied immediately » à placer en suffixe d'une ligne dont le
/// réglage agit tout de suite (Processeur, §3.3).
pub fn immediate_tag() -> gtk::Widget {
    tag(
        "media-playback-start-symbolic",
        &gettext("Applied immediately"),
        "dim-label",
    )
}

/// Étiquette « Pending » à placer en suffixe d'une ligne modifiée mais pas
/// encore appliquée. La rendre visible ou non selon l'état du backend.
pub fn pending_tag() -> gtk::Widget {
    tag("document-modified-symbolic", &gettext("Pending"), "accent")
}

/// Description de groupe pour une section de réglages immédiats.
pub fn immediate_group_description() -> String {
    gettext("These settings take effect immediately; they are not part of the pending changes.")
}

fn tag(icon: &str, text: &str, class: &str) -> gtk::Widget {
    let image = gtk::Image::from_icon_name(icon);
    image.set_accessible_role(gtk::AccessibleRole::Presentation);
    let label = gtk::Label::new(Some(text));
    label.add_css_class("caption");
    let tag = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(4)
        .valign(gtk::Align::Center)
        .css_classes([class])
        .build();
    tag.append(&image);
    tag.append(&label);
    tag.upcast()
}
