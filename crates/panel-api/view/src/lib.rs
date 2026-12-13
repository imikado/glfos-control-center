//! Partie GTK du contrat des panneaux (spec §4.3) : `PanelView`, `ViewContext`.
//!
//! Crate séparée de `glfos-panel-api` (et non une feature) pour que le helper
//! ne soit jamais lié à GTK, même quand tout le workspace est compilé ensemble
//! (voir la documentation de `glfos-panel-api`). Seules les crates `ui` des
//! panneaux, `ui-kit`, `registry-views` et `app` en dépendent (§4.2, §4.7).

use std::rc::Rc;

pub use adw;
pub use gtk;

/// Services de la fenêtre principale offerts aux pages d'un panneau.
/// Implémenté par `crates/app` (IMPL-04) ; les tests fournissent une doublure.
pub trait ViewServices {
    /// Notification légère (`AdwToast`, §7).
    fn toast(&self, message: &str);

    /// L'état du backend a changé : la fenêtre relit `has_pending_changes()`
    /// et `pending_summary()` (pastille, barre d'attente, §3.3).
    fn pending_changed(&self);

    /// Demande un rechargement du panneau (`load_job()` puis `on_loaded()`,
    /// hors du thread GTK).
    fn request_reload(&self);

    /// Erreur à afficher dans un `AdwAlertDialog` (avec « Copier le rapport »).
    fn show_error(&self, title: &str, detail: &str);
}

/// Contexte passé à [`PanelView::build`] : navigation du panneau et services
/// de la fenêtre. Le backend partagé (`Rc<RefCell<Backend>>`) est donné à la
/// vue à sa construction par le registre (`view(backend)` de la crate `ui`),
/// avec son type concret : la vue n'appelle que les cas d'usage du backend,
/// jamais les adaptateurs (§4.3).
#[derive(Clone)]
pub struct ViewContext {
    /// Pile de navigation du panneau, pour pousser des sous-pages
    /// (ajout, édition, §3.1).
    pub navigation: adw::NavigationView,
    /// Services de la fenêtre principale.
    pub services: Rc<dyn ViewServices>,
}

/// Interface GTK du panneau (crate `ui`), construite à la première ouverture.
pub trait PanelView {
    /// Construit la page d'accueil du panneau.
    fn build(&self, ctx: &ViewContext) -> gtk::Widget;

    /// Met à jour les widgets après `on_loaded()` / `on_load_failed()` ou un
    /// changement d'état du backend.
    fn refresh(&self);

    /// Appelé quand le panneau devient visible ou cesse de l'être (par
    /// exemple pour ne sonder l'état du système que panneau visible, §6.6).
    /// Ne fait rien par défaut.
    fn set_visible(&self, _visible: bool) {}
}
