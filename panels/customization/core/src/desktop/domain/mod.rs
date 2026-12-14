//! Domaine de la fonctionnalité `desktop` : bureau GNOME ou Plasma
//! (`glf.environment.type`). Sans E/S. Un changement de bureau ne peut pas
//! s'appliquer à chaud sur la session en cours : reconstruction `boot`.

use std::sync::Arc;

use glfos_customized::Catalog;
use glfos_panel_api::ValidationError;

/// Bureau chargé et bureau choisi.
#[derive(Debug, Clone, Default)]
pub struct DesktopChoice {
    catalog: Option<Arc<Catalog>>,
    loaded: String,
    current: String,
}

impl DesktopChoice {
    /// Charge le catalogue et le bureau de départ.
    pub fn load(&mut self, catalog: Arc<Catalog>, desktop: String) {
        self.catalog = Some(catalog);
        self.loaded = desktop.clone();
        self.current = desktop;
    }

    /// Oublie tout.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    /// Bureaux du catalogue (vide : le catalogue ne les publie pas, rien à
    /// choisir).
    pub fn names(&self) -> Vec<String> {
        self.catalog
            .as_ref()
            .map(|c| c.desktops.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Libellé (msgid) d'un bureau du catalogue.
    pub fn label(&self, desktop: &str) -> Option<String> {
        let catalog = self.catalog.as_ref()?;
        let app = catalog.desktops.get(desktop)?;
        Some(app.label.msgid().to_owned())
    }

    /// Bureau choisi.
    pub fn current(&self) -> &str {
        &self.current
    }

    /// Bureau lu au chargement.
    pub fn loaded(&self) -> &str {
        &self.loaded
    }

    /// Choisit un bureau du catalogue ; faux s'il est inconnu.
    pub fn select(&mut self, desktop: &str) -> bool {
        let known = self
            .catalog
            .as_ref()
            .is_some_and(|c| c.desktops.contains_key(desktop));
        if known {
            self.current = desktop.to_owned();
        }
        known
    }

    /// Revient au bureau chargé.
    pub fn reset(&mut self) {
        self.current = self.loaded.clone();
    }

    /// Le bureau a changé depuis le chargement.
    pub fn changed(&self) -> bool {
        self.current != self.loaded
    }

    /// Bureau inconnu du catalogue : refusé (glf-customizer : « bureau
    /// inconnu »), sauf si le catalogue n'en publie aucun.
    pub fn validate(&self) -> Vec<ValidationError> {
        match &self.catalog {
            Some(c) if !c.desktops.is_empty() && !c.desktops.contains_key(&self.current) => {
                vec![
                    ValidationError::new("The desktop is not in the GLF OS catalog")
                        .at("desktop", "desktop"),
                ]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selecting_a_desktop() {
        let catalog = Arc::new(
            Catalog::parse(
                r#"{"groups":{},"profiles":{},"desktops":{"gnome":{"label":"GNOME"},"plasma":{"label":"Plasma"}}}"#,
            )
            .unwrap(),
        );
        let mut d = DesktopChoice::default();
        d.load(catalog, "gnome".into());
        assert_eq!(d.names(), ["gnome", "plasma"]);
        assert!(!d.select("kde") && !d.changed());
        assert!(d.select("plasma") && d.changed());
        assert_eq!(d.label("plasma").as_deref(), Some("Plasma"));
        d.reset();
        assert_eq!(d.current(), "gnome");
        assert!(d.validate().is_empty());
    }
}
