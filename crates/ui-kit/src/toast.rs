//! Notifications légères (`AdwToast`, spec §7).

use adw::prelude::*;

/// Superposition de toasts de la fenêtre principale.
#[derive(Clone)]
pub struct Toaster {
    overlay: adw::ToastOverlay,
}

impl Default for Toaster {
    fn default() -> Self {
        Self::new()
    }
}

impl Toaster {
    /// Superposition vide ; y placer le contenu par [`Toaster::set_child`].
    pub fn new() -> Self {
        Toaster {
            overlay: adw::ToastOverlay::new(),
        }
    }

    /// Contenu recouvert par les toasts.
    pub fn set_child(&self, child: &impl IsA<gtk::Widget>) {
        self.overlay.set_child(Some(child));
    }

    /// Widget à insérer dans la fenêtre.
    pub fn widget(&self) -> &adw::ToastOverlay {
        &self.overlay
    }

    /// Affiche un message court (lu par les lecteurs d'écran : `AdwToast`
    /// l'annonce lui-même).
    pub fn toast(&self, message: &str) {
        let toast = adw::Toast::new(&crate::text::gtk_text(message));
        toast.set_timeout(4);
        self.overlay.add_toast(toast);
    }

    /// Affiche un message avec un bouton d'action.
    pub fn toast_with_action(&self, message: &str, button: &str, on_click: impl Fn() + 'static) {
        let toast = adw::Toast::new(&crate::text::gtk_text(message));
        toast.set_button_label(Some(&crate::text::gtk_text(button)));
        toast.set_timeout(8);
        toast.connect_button_clicked(move |_| on_click());
        self.overlay.add_toast(toast);
    }
}
