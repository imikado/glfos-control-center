//! Petits assemblages de widgets communs aux pages du panneau.

use adw::prelude::*;

/// Page de formulaire : groupes, message d'erreur, bouton d'action.
pub(crate) fn form_page(
    groups: &[&adw::PreferencesGroup],
    error: &gtk::Label,
    action: &gtk::Button,
) -> gtk::ScrolledWindow {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    for group in groups {
        content.append(*group);
    }
    content.append(error);
    content.append(action);
    let clamp = adw::Clamp::builder()
        .maximum_size(640)
        .child(&content)
        .build();
    gtk::ScrolledWindow::builder().child(&clamp).build()
}

/// Étiquette d'erreur de validation.
pub(crate) fn error_label() -> gtk::Label {
    gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(["error", "caption"])
        .visible(false)
        .build()
}

/// Bouton d'action principal d'un formulaire.
pub(crate) fn action_button(label: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(glfos_ui_kit::gtk_text(label).as_ref())
        .css_classes(["suggested-action", "pill"])
        .halign(gtk::Align::Center)
        .build()
}

/// Bouton « ajouter » d'en-tête de groupe.
pub(crate) fn add_button(tooltip: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .tooltip_text(glfos_ui_kit::gtk_text(tooltip).as_ref())
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&glfos_ui_kit::gtk_text(
        tooltip,
    ))]);
    button
}

/// Bouton « supprimer » d'une ligne.
pub(crate) fn delete_button(tooltip: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .tooltip_text(glfos_ui_kit::gtk_text(tooltip).as_ref())
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&glfos_ui_kit::gtk_text(
        tooltip,
    ))]);
    button
}

/// Liste de choix à partir de textes.
pub(crate) fn combo(title: &str, items: &[String]) -> adw::ComboRow {
    let items: Vec<_> = items.iter().map(|i| glfos_ui_kit::gtk_text(i)).collect();
    let strings: Vec<&str> = items.iter().map(|i| i.as_ref()).collect();
    adw::ComboRow::builder()
        .title(glfos_ui_kit::gtk_text(title).as_ref())
        .model(&gtk::StringList::new(&strings))
        .build()
}

/// Affiche ou masque l'erreur ; vide : masquée.
pub(crate) fn show_error(label: &gtk::Label, message: Option<&str>) {
    label.set_label(&glfos_ui_kit::gtk_text(message.unwrap_or("")));
    label.set_visible(message.is_some());
}

/// Exécute `job` hors du thread GTK puis appelle `done` sur le thread GTK.
pub(crate) fn spawn<T: Send + 'static>(
    job: Box<dyn FnOnce() -> T + Send>,
    done: impl FnOnce(T) + 'static,
) {
    gtk::glib::spawn_future_local(async move {
        if let Ok(result) = gtk::gio::spawn_blocking(job).await {
            done(result);
        }
    });
}
