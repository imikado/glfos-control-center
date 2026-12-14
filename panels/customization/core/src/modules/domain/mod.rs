//! Domaine de la fonctionnalité `modules` : activation des groupes et des
//! applications du catalogue (`glf.features.<groupe>[.apps.<app>].enable`).
//! Sans E/S.
//!
//! L'état est porté par les applications : un groupe est actif quand au moins
//! une de ses applications l'est. Décocher la dernière application d'un groupe
//! décoche donc le groupe.

use std::collections::BTreeMap;
use std::sync::Arc;

use glfos_customized::Catalog;
use glfos_panel_api::ValidationError;

type AppKey = (String, String);

/// Applications du catalogue et leur état.
#[derive(Debug, Clone, Default)]
pub struct ModuleSet {
    catalog: Option<Arc<Catalog>>,
    /// Profil dont les préréglages servent de défaut.
    profile: String,
    apps: BTreeMap<AppKey, bool>,
    loaded: BTreeMap<AppKey, bool>,
    loaded_profile: String,
}

impl ModuleSet {
    /// Charge le catalogue, le profil de départ et les surcharges enregistrées.
    pub fn load(
        &mut self,
        catalog: Arc<Catalog>,
        profile: &str,
        overrides: &BTreeMap<String, bool>,
    ) {
        self.catalog = Some(catalog);
        self.profile = profile.to_owned();
        self.loaded_profile = profile.to_owned();
        self.seed(overrides);
        self.loaded = self.apps.clone();
    }

    /// Oublie tout.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    /// (Re)calcule l'état de chaque application : surcharge de l'application,
    /// puis état du groupe, puis exception du profil ou valeur `default`.
    fn seed(&mut self, overrides: &BTreeMap<String, bool>) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        let in_profile = catalog.profile_groups(&self.profile);
        self.apps.clear();
        for (g, group) in &catalog.groups {
            let group_default = in_profile.contains(g);
            let group_enabled = overrides
                .get(&format!("{g}.enable"))
                .copied()
                .unwrap_or(group_default);
            for a in group.apps.keys() {
                let enabled = overrides
                    .get(&format!("{g}.apps.{a}.enable"))
                    .copied()
                    .unwrap_or_else(|| {
                        group_enabled && catalog.profile_app_default(&self.profile, g, a)
                    });
                self.apps.insert((g.clone(), a.clone()), enabled);
            }
        }
    }

    /// Changer de profil, c'est repartir de ses préréglages.
    pub fn reseed_for(&mut self, profile: &str) {
        self.profile = profile.to_owned();
        self.seed(&BTreeMap::new());
    }

    /// Le groupe est préactivé par le profil courant.
    pub fn group_default(&self, group: &str) -> bool {
        self.catalog
            .as_ref()
            .is_some_and(|c| c.profile_groups(&self.profile).iter().any(|g| g == group))
    }

    /// Application active.
    pub fn app_enabled(&self, group: &str, app: &str) -> bool {
        self.apps
            .get(&(group.to_owned(), app.to_owned()))
            .copied()
            .unwrap_or(false)
    }

    /// Groupe actif : au moins une application active ; sans application, le
    /// défaut du profil.
    pub fn group_enabled(&self, group: &str) -> bool {
        let mut has_app = false;
        for ((g, _), v) in &self.apps {
            if g == group {
                has_app = true;
                if *v {
                    return true;
                }
            }
        }
        !has_app && self.group_default(group)
    }

    /// Catalogue chargé (pour les pages).
    pub fn catalog(&self) -> Option<&Catalog> {
        self.catalog.as_deref()
    }

    /// Active ou désactive une application connue.
    pub fn set_app(&mut self, group: &str, app: &str, value: bool) {
        if let Some(v) = self.apps.get_mut(&(group.to_owned(), app.to_owned())) {
            *v = value;
        }
    }

    /// Bascule un groupe : la valeur est appliquée à toutes ses applications.
    pub fn set_group(&mut self, group: &str, value: bool) {
        for ((g, _), v) in &mut self.apps {
            if g == group {
                *v = value;
            }
        }
    }

    /// Revient à l'état chargé.
    pub fn reset(&mut self) {
        self.apps = self.loaded.clone();
        self.profile = self.loaded_profile.clone();
    }

    /// Applications dont l'état a changé depuis le chargement.
    pub fn changes(&self) -> Vec<(String, String, bool)> {
        self.apps
            .iter()
            .filter(|(k, v)| self.loaded.get(*k) != Some(*v))
            .map(|((g, a), v)| (g.clone(), a.clone(), *v))
            .collect()
    }

    /// Des applications ont changé depuis le chargement.
    pub fn changed(&self) -> bool {
        self.apps != self.loaded
    }

    /// Valeurs à écrire pour `glf.features.*` : un groupe seulement s'il
    /// diffère du profil ; pour un groupe actif, une valeur explicite par
    /// application, afin de conserver la sélection lors d'un changement de
    /// version du catalogue. Triées par chemin.
    pub fn overrides_for_write(&self) -> Vec<(String, bool)> {
        let Some(catalog) = &self.catalog else {
            return vec![];
        };
        let mut out = Vec::new();
        for (name, group) in &catalog.groups {
            let default = self.group_default(name);
            let wanted = self.group_enabled(name);
            if wanted != default {
                out.push((format!("{name}.enable"), wanted));
            }
            if wanted {
                for app in group.apps.keys() {
                    out.push((
                        format!("{name}.apps.{app}.enable"),
                        self.app_enabled(name, app),
                    ));
                }
            }
        }
        out.sort();
        out
    }

    /// Chaque surcharge écrite doit être connue du catalogue (glf-customizer
    /// refusait « app inconnue » côté root).
    pub fn validate(&self) -> Vec<ValidationError> {
        let Some(catalog) = &self.catalog else {
            return vec![];
        };
        self.overrides_for_write()
            .into_iter()
            .filter(|(path, _)| !catalog.knows_override(path))
            .map(|(path, _)| {
                ValidationError::new(format!("Unknown application in the catalog: {path}"))
                    .at("modules", "app")
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Arc<Catalog> {
        Arc::new(
            Catalog::parse(
                r#"{"profiles":{"mini":["internet"],"standard":["internet","office"]},
                "groups":{
                  "internet":{"label":"I","apps":{"firefox":{"label":"F"},"brave":{"label":"B","default":false}}},
                  "office":{"label":"O","apps":{"lo":{"label":"L"}}},
                  "gaming":{"label":"G","apps":{"steam":{"label":"S"}}}}}"#,
            )
            .unwrap(),
        )
    }

    #[test]
    fn profile_presets_seed_the_apps() {
        let mut m = ModuleSet::default();
        m.load(catalog(), "standard", &BTreeMap::new());
        assert!(m.app_enabled("internet", "firefox"));
        assert!(!m.app_enabled("internet", "brave"), "default: false");
        assert!(m.app_enabled("office", "lo"));
        assert!(!m.app_enabled("gaming", "steam"));
        assert!(!m.changed());
        // Rien à écrire pour un état conforme au profil, sauf les applications
        // des groupes actifs.
        assert_eq!(
            m.overrides_for_write(),
            [
                ("internet.apps.brave.enable".to_owned(), false),
                ("internet.apps.firefox.enable".to_owned(), true),
                ("office.apps.lo.enable".to_owned(), true),
            ]
        );
    }

    #[test]
    fn the_group_follows_its_apps() {
        let mut m = ModuleSet::default();
        m.load(catalog(), "mini", &BTreeMap::new());
        m.set_app("internet", "firefox", false);
        assert!(!m.group_enabled("internet"));
        assert!(m
            .overrides_for_write()
            .contains(&("internet.enable".to_owned(), false)));
        m.set_group("gaming", true);
        assert!(m.group_enabled("gaming") && m.changed());
        assert_eq!(m.changes().len(), 2);
        m.reset();
        assert!(!m.changed());
    }

    #[test]
    fn persisted_overrides_win_and_changing_profile_reseeds() {
        let overrides: BTreeMap<String, bool> = [
            ("gaming.enable".to_owned(), true),
            ("internet.apps.firefox.enable".to_owned(), false),
        ]
        .into();
        let mut m = ModuleSet::default();
        m.load(catalog(), "mini", &overrides);
        assert!(m.app_enabled("gaming", "steam"));
        assert!(!m.app_enabled("internet", "firefox"));
        m.reseed_for("standard");
        assert!(m.app_enabled("internet", "firefox") && !m.app_enabled("gaming", "steam"));
        assert!(m.changed());
        assert!(m.validate().is_empty());
    }
}
