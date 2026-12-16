//! Page d'accueil d'un panneau : dispose les pages de ses fonctionnalités
//! (spec §4.8 « Pages »), sans logique propre.
//!
//! Une fonctionnalité fournit soit un `AdwPreferencesGroup` affiché sur la
//! page d'accueil ([`PanelHome::add_section`]), soit une page poussée dans
//! l'`AdwNavigationView` du panneau ([`PanelHome::add_feature_page`]).
//!
//! ```ignore
//! fn build(&self, ctx: &ViewContext) -> gtk::Widget {
//!     let home = PanelHome::new(ctx);
//!     home.add_section(&rules::group(&self.backend, ctx));
//!     home.add_feature_page(&gettext("Presets"), None, "view-list-symbolic",
//!         move || presets::page(&backend, &ctx));
//!     home.widget()
//! }
//! ```

use adw::prelude::*;
use glfos_panel_view::ViewContext;

/// Page d'accueil d'un panneau.
pub struct PanelHome {
    page: adw::PreferencesPage,
    navigation: adw::NavigationView,
    links: adw::PreferencesGroup,
    links_added: std::cell::Cell<bool>,
}

impl PanelHome {
    /// Page vide, rattachée à la navigation du panneau.
    pub fn new(ctx: &ViewContext) -> Self {
        PanelHome {
            page: adw::PreferencesPage::new(),
            navigation: ctx.navigation.clone(),
            links: adw::PreferencesGroup::new(),
            links_added: std::cell::Cell::new(false),
        }
    }

    /// Ajoute la section d'une fonctionnalité, dans l'ordre d'appel.
    pub fn add_section(&self, group: &impl IsA<adw::PreferencesGroup>) {
        self.page.add(group);
    }

    /// Ajoute un lien vers la page d'une fonctionnalité ; `build` construit la
    /// page à chaque ouverture (contenu à jour du backend).
    pub fn add_feature_page(
        &self,
        title: &str,
        subtitle: Option<&str>,
        icon_name: &str,
        build: impl Fn() -> gtk::Widget + 'static,
    ) {
        if !self.links_added.replace(true) {
            self.page.add(&self.links);
        }
        let row = adw::ActionRow::builder()
            .title(crate::text::markup(title).as_str())
            .activatable(true)
            .build();
        if let Some(subtitle) = subtitle {
            row.set_subtitle(crate::text::markup(subtitle).as_str());
        }
        let icon = gtk::Image::from_icon_name(icon_name);
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        row.add_prefix(&icon);
        let arrow = gtk::Image::from_icon_name("go-next-symbolic");
        arrow.set_accessible_role(gtk::AccessibleRole::Presentation);
        row.add_suffix(&arrow);
        let navigation = self.navigation.clone();
        let title = title.to_owned();
        row.connect_activated(move |_| {
            let content = build();
            push_page(&navigation, &title, &content);
        });
        self.links.add(&row);
    }

    /// La page à renvoyer depuis `PanelView::build`.
    pub fn widget(&self) -> gtk::Widget {
        self.page.clone().upcast()
    }
}

/// Pousse une sous-page (ajout, édition) avec sa barre de titre et son
/// bouton retour, dans la navigation du panneau (§3.1).
pub fn push_page(navigation: &adw::NavigationView, title: &str, content: &impl IsA<gtk::Widget>) {
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(content));
    let page = adw::NavigationPage::builder()
        .title(crate::text::gtk_text(title))
        .child(&toolbar)
        .build();
    navigation.push(&page);
}
