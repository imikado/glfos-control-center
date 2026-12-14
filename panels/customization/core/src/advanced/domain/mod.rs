//! Domaine de la fonctionnalité `advanced` : mode avancé du catalogue
//! `advanced.json` (case « mode avancé » et réglages `enum`). Sans E/S.
//!
//! Le nom de la machine (entrée `text`) et les comptes (entrée `accounts`) ne
//! sont **pas** ici : ils appartiennent aux panneaux À propos et Utilisateurs.
//! Leurs clés de l'état durable sont conservées.

use std::sync::Arc;

use glfos_customized::{AdvancedCatalog, Selection};
use glfos_panel_api::ValidationError;

/// Choix avancés chargés et choix courants.
#[derive(Debug, Clone, Default)]
pub struct AdvancedChoices {
    catalog: Option<Arc<AdvancedCatalog>>,
    loaded: Selection,
    current: Selection,
}

impl AdvancedChoices {
    /// Charge le catalogue et les choix enregistrés. Sans catalogue, l'état
    /// durable n'est pas interprété ; une valeur hors des choix est écartée
    /// pour ne pas faire refuser l'application.
    pub fn load(&mut self, catalog: Option<Arc<AdvancedCatalog>>, stored: &Selection) {
        let selection = match &catalog {
            Some(adv) => Selection {
                mode: stored.mode,
                values: stored
                    .values
                    .iter()
                    .filter(|(id, value)| adv.setting(id).is_some() && adv.accepts(id, value))
                    .map(|(id, value)| (id.clone(), value.clone()))
                    .collect(),
            },
            None => Selection::default(),
        };
        self.catalog = catalog;
        self.loaded = selection.clone();
        self.current = selection;
    }

    /// Oublie tout.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    /// Le catalogue du mode avancé existe (sinon la case n'apparaît pas).
    pub fn available(&self) -> bool {
        self.catalog.is_some()
    }

    /// Catalogue (lecture, pour les pages).
    pub fn catalog(&self) -> Option<&AdvancedCatalog> {
        self.catalog.as_deref()
    }

    /// Case « mode avancé » : `None` tant qu'elle n'a jamais été connue.
    pub fn mode(&self) -> Option<bool> {
        self.current.mode
    }

    /// Choix affiché pour une entrée : sa valeur, sinon le défaut du catalogue.
    pub fn choice(&self, id: &str) -> Option<&str> {
        self.current
            .values
            .get(id)
            .map(String::as_str)
            .or_else(|| Some(self.catalog.as_ref()?.setting(id)?.default.as_str()))
    }

    /// Choisit une valeur ; faux si elle n'est pas un choix de l'entrée.
    pub fn set_value(&mut self, id: &str, value: &str) -> bool {
        let Some(adv) = &self.catalog else {
            return false;
        };
        if adv.setting(id).is_none() || !adv.accepts(id, value) {
            return false;
        }
        self.current.values.insert(id.to_owned(), value.to_owned());
        true
    }

    /// Coche ou décoche la case. Décocher met les choix en sommeil
    /// (`Some(false)`) ; une case jamais appliquée et sans choix redevient
    /// inconnue : rien n'est alors écrit.
    pub fn set_mode(&mut self, on: bool) {
        self.current.mode = if on {
            Some(true)
        } else if self.loaded.mode.is_none() && self.current.values.is_empty() {
            None
        } else {
            Some(false)
        };
    }

    /// Revient aux choix chargés.
    pub fn reset(&mut self) {
        self.current = self.loaded.clone();
    }

    /// Les choix ont changé depuis le chargement.
    pub fn changed(&self) -> bool {
        self.current != self.loaded
    }

    /// Choix chargés.
    pub fn loaded(&self) -> &Selection {
        &self.loaded
    }

    /// Choix courants.
    pub fn current(&self) -> &Selection {
        &self.current
    }

    /// Affectations de la région gérée de `customized.nix`.
    pub fn assignments(&self) -> Vec<(String, String)> {
        self.catalog
            .as_ref()
            .map(|adv| adv.assignments(&self.current))
            .unwrap_or_default()
    }

    /// Une entrée `boot` change-t-elle de valeur effective ?
    pub fn boot_required(&self) -> bool {
        self.catalog
            .as_ref()
            .is_some_and(|adv| adv.boot_required(&self.loaded, &self.current))
    }

    /// Chaque valeur écrite doit être un choix de son entrée, et la case doit
    /// être connue (glf-customizer : « choix avancé sans --advanced-mode »).
    pub fn validate(&self) -> Vec<ValidationError> {
        let Some(adv) = &self.catalog else {
            return vec![];
        };
        self.current
            .values
            .iter()
            .filter(|(id, value)| !adv.accepts(id, value))
            .map(|(id, _)| {
                ValidationError::new("An advanced setting has a value outside its choices")
                    .at("advanced", id.clone())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &str = include_str!("../../demo/advanced.json");

    fn loaded(mode: Option<bool>) -> AdvancedChoices {
        let catalog = Arc::new(AdvancedCatalog::parse(CATALOG).unwrap().0);
        let mut a = AdvancedChoices::default();
        a.load(
            Some(catalog),
            &Selection {
                mode,
                values: [
                    ("plymouth-theme".to_owned(), "rising".to_owned()),
                    ("plymouth-theme-gone".to_owned(), "x".to_owned()),
                    ("hostname".to_owned(), "glf-host".to_owned()),
                ]
                .into(),
            },
        );
        a
    }

    #[test]
    fn only_enum_choices_of_the_catalog_are_kept() {
        let a = loaded(Some(true));
        assert_eq!(a.current().values.len(), 1, "hostname belongs to About");
        assert_eq!(a.choice("plymouth-theme"), Some("rising"));
        assert_eq!(a.choice("update-level"), Some("fast"), "catalog default");
        assert!(!a.changed() && a.validate().is_empty());
    }

    #[test]
    fn choices_are_checked_and_boot_entries_detected() {
        let mut a = loaded(Some(true));
        assert!(!a.set_value("update-level", "turbo"));
        assert!(!a.set_value("hostname", "x"));
        assert!(a.set_value("update-level", "balanced") && a.changed());
        assert!(!a.boot_required(), "switch entry");
        assert!(a.set_value("plymouth-theme", "glf"));
        assert!(a.boot_required(), "boot entry changed");
        a.reset();
        assert!(!a.changed());
    }

    #[test]
    fn unchecking_a_never_known_box_leaves_it_unknown() {
        let mut a = loaded(None);
        a.current.values.clear();
        a.set_mode(true);
        assert_eq!(a.mode(), Some(true));
        a.set_mode(false);
        assert_eq!(a.mode(), None);
        let mut b = loaded(Some(true));
        b.set_mode(false);
        assert_eq!(b.mode(), Some(false));
        let assignments = b.assignments();
        assert_eq!(
            assignments,
            [("glf.advanced.enable".to_owned(), "false".to_owned())]
        );
    }
}
