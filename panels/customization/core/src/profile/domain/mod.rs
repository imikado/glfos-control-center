//! Domaine de la fonctionnalité `profile` : le profil (mini, standard, studio,
//! studio-pro, streamers…) est un preset de groupes d'applications publié par
//! le catalogue. Sans E/S.

use std::sync::Arc;

use glfos_customized::Catalog;
use glfos_panel_api::ValidationError;

/// Profil chargé et profil choisi.
#[derive(Debug, Clone, Default)]
pub struct ProfileChoice {
    catalog: Option<Arc<Catalog>>,
    loaded: String,
    current: String,
}

impl ProfileChoice {
    /// Charge le catalogue et le profil de départ.
    pub fn load(&mut self, catalog: Arc<Catalog>, profile: String) {
        self.catalog = Some(catalog);
        self.loaded = profile.clone();
        self.current = profile;
    }

    /// Oublie tout.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    /// Profils du catalogue, par ordre alphabétique des identifiants.
    pub fn names(&self) -> Vec<String> {
        self.catalog
            .as_ref()
            .map(|c| c.profiles.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Profil choisi (vide tant que le panneau n'est pas chargé).
    pub fn current(&self) -> &str {
        &self.current
    }

    /// Profil lu au chargement.
    pub fn loaded(&self) -> &str {
        &self.loaded
    }

    /// Groupes préactivés par un profil, dans l'ordre du catalogue.
    pub fn groups_of(&self, profile: &str) -> Vec<String> {
        self.catalog
            .as_ref()
            .map(|c| c.profile_groups(profile))
            .unwrap_or_default()
    }

    /// Choisit un profil du catalogue ; faux s'il est inconnu.
    pub fn select(&mut self, profile: &str) -> bool {
        let known = self
            .catalog
            .as_ref()
            .is_some_and(|c| c.profiles.contains_key(profile));
        if known {
            self.current = profile.to_owned();
        }
        known
    }

    /// Revient au profil chargé.
    pub fn reset(&mut self) {
        self.current = self.loaded.clone();
    }

    /// Le profil a changé depuis le chargement.
    pub fn changed(&self) -> bool {
        self.current != self.loaded
    }

    /// Un profil absent du catalogue bloquerait l'application (glf-customizer
    /// la refusait : « profil inconnu »).
    pub fn validate(&self) -> Vec<ValidationError> {
        match &self.catalog {
            Some(c) if !c.profiles.contains_key(&self.current) => {
                vec![
                    ValidationError::new("The profile is not in the GLF OS catalog")
                        .at("profile", "profile"),
                ]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Arc<Catalog> {
        Arc::new(
            Catalog::parse(r#"{"groups":{},"profiles":{"mini":["a"],"standard":["a","b"]}}"#)
                .unwrap(),
        )
    }

    #[test]
    fn selecting_only_known_profiles() {
        let mut p = ProfileChoice::default();
        p.load(catalog(), "standard".into());
        assert!(!p.changed());
        assert!(!p.select("nope"));
        assert!(p.select("mini") && p.changed());
        assert_eq!(p.groups_of("mini"), ["a"]);
        assert_eq!(p.names(), ["mini", "standard"]);
        p.reset();
        assert_eq!(p.current(), "standard");
        assert!(p.validate().is_empty());
    }
}
