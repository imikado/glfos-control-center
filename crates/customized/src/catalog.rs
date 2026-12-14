//! Catalogue des profils, bureaux, groupes et applications : miroir tolérant
//! de `/etc/glf/customizer/catalog.json`, publié par glf-os (source de vérité,
//! en lecture seule).
//!
//! Les libellés sont des **msgids anglais** : la traduction (domaine gettext
//! `glf-catalog`, [`CATALOG_DOMAIN`]) est faite par l'interface, cette crate
//! ne dépend ni de gettext ni de GLib.

use std::collections::BTreeMap;

use serde::Deserialize;

/// Domaine gettext des libellés du catalogue, dont les traductions sont
/// publiées par glf-os à côté du catalogue.
pub const CATALOG_DOMAIN: &str = "glf-catalog";

/// Libellé du catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Label {
    /// msgid anglais, traduit via le domaine `glf-catalog`.
    Msgid(String),
    /// Ancien format `{ fr = ...; en = ...; }` des catalogues glf-os antérieurs.
    Legacy {
        /// Texte français.
        fr: String,
        /// Texte anglais.
        en: String,
    },
}

impl Label {
    /// Texte à traduire (msgid) ; pour l'ancien format, le texte anglais.
    pub fn msgid(&self) -> &str {
        match self {
            Label::Msgid(msgid) => msgid,
            Label::Legacy { en, .. } => en,
        }
    }

    /// Texte pour une langue : l'ancien format porte les deux langues,
    /// `french` choisit le français. Le nouveau format n'a que le msgid, que
    /// l'interface traduit.
    pub fn legacy_text(&self, french: bool) -> Option<&str> {
        match self {
            Label::Msgid(_) => None,
            Label::Legacy { fr, en } => Some(if french { fr } else { en }),
        }
    }
}

/// Une application au sein d'un groupe, éventuellement rangée dans une section.
#[derive(Debug, Clone, Deserialize)]
pub struct App {
    /// Libellé.
    pub label: Label,
    /// Section du groupe.
    #[serde(default)]
    pub section: Option<String>,
    /// Valeur par défaut lorsque le groupe est actif. Les anciens catalogues
    /// n'ont pas ce champ : `true` préserve leur comportement historique.
    #[serde(default = "default_true")]
    pub default: bool,
}

fn default_true() -> bool {
    true
}

/// Sous-section d'un groupe ; l'ordre de déclaration est l'ordre d'affichage.
#[derive(Debug, Clone, Deserialize)]
pub struct Section {
    /// Identifiant.
    pub id: String,
    /// Libellé.
    pub label: Label,
}

/// Un groupe de fonctionnalités (gaming, office, ...).
#[derive(Debug, Clone, Deserialize)]
pub struct Group {
    /// Libellé.
    pub label: Label,
    /// Description.
    #[serde(default)]
    pub description: Option<Label>,
    /// Sections, dans l'ordre d'affichage.
    #[serde(default)]
    pub sections: Vec<Section>,
    /// Applications.
    #[serde(default)]
    pub apps: BTreeMap<String, App>,
}

/// Titre de section (aucun pour les apps hors section) et ses apps.
pub type SectionApps<'a> = (Option<&'a Label>, Vec<(&'a String, &'a App)>);

impl Group {
    /// Apps regroupées pour l'affichage : d'abord celles sans section (ou à
    /// section inconnue), puis chaque section non vide dans l'ordre déclaré.
    pub fn apps_by_section(&self) -> Vec<SectionApps<'_>> {
        let in_section = |app: &App, id: &str| app.section.as_deref() == Some(id);
        let unsectioned = self
            .apps
            .iter()
            .filter(|(_, a)| !self.sections.iter().any(|s| in_section(a, &s.id)));
        let mut out = vec![(None, unsectioned.collect::<Vec<_>>())];
        for section in &self.sections {
            let apps = self
                .apps
                .iter()
                .filter(|(_, a)| in_section(a, &section.id))
                .collect();
            out.push((Some(&section.label), apps));
        }
        out.retain(|(_, apps)| !apps.is_empty());
        out
    }
}

/// Le catalogue complet, miroir de `/etc/glf/customizer/catalog.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct Catalog {
    /// Groupes de fonctionnalités.
    pub groups: BTreeMap<String, Group>,
    /// Profils : groupes préactivés.
    pub profiles: BTreeMap<String, Vec<String>>,
    /// Bureaux.
    #[serde(default)]
    pub desktops: BTreeMap<String, App>,
    /// Exceptions par profil, groupe puis application. Le champ est optionnel
    /// pour qu'un Customizer récent reste compatible avec un ancien catalogue.
    #[serde(default, rename = "profileAppOverrides")]
    pub profile_app_overrides: BTreeMap<String, BTreeMap<String, BTreeMap<String, bool>>>,
}

impl Catalog {
    /// Lit le catalogue ; tout champ inconnu d'une version future est ignoré.
    pub fn parse(content: &str) -> Result<Self, String> {
        serde_json::from_str(content).map_err(|e| e.to_string())
    }

    /// Liste des groupes préactivés par défaut pour un profil donné.
    pub fn profile_groups(&self, profile: &str) -> Vec<String> {
        self.profiles.get(profile).cloned().unwrap_or_default()
    }

    /// Valeur d'une application quand son groupe est actif pour `profile`.
    pub fn profile_app_default(&self, profile: &str, group: &str, app: &str) -> bool {
        self.profile_app_overrides
            .get(profile)
            .and_then(|groups| groups.get(group))
            .and_then(|apps| apps.get(app))
            .copied()
            .or_else(|| self.groups.get(group)?.apps.get(app).map(|app| app.default))
            .unwrap_or(true)
    }

    /// Une surcharge `glf.features.<chemin>` est-elle connue du catalogue ?
    /// (`<groupe>.enable` ou `<groupe>.apps.<app>.enable`.)
    pub fn knows_override(&self, path: &str) -> bool {
        let Some(rest) = path.strip_suffix(".enable") else {
            return false;
        };
        let parts: Vec<&str> = rest.split('.').collect();
        match parts.as_slice() {
            [group] => self.groups.contains_key(*group),
            [group, "apps", app] => self
                .groups
                .get(*group)
                .is_some_and(|entry| entry.apps.contains_key(*app)),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_catalog_defaults_apps_to_enabled() {
        let catalog = Catalog::parse(
            r#"{"groups":{"internet":{"label":{"fr":"Internet","en":"Internet"},
                "apps":{"firefox":{"label":{"fr":"Firefox","en":"Firefox"}}}}},
                "profiles":{"mini":["internet"]}}"#,
        )
        .unwrap();
        assert!(catalog.profile_app_default("mini", "internet", "firefox"));
        let label = &catalog.groups["internet"].label;
        assert_eq!(label.msgid(), "Internet");
        assert_eq!(label.legacy_text(true), Some("Internet"));
    }

    #[test]
    fn profile_override_wins_and_unknown_fields_are_ignored() {
        let catalog = Catalog::parse(
            r#"{"groups":{"internet":{"label":"Internet",
                "apps":{"freetube":{"label":"FreeTube","default":true}}}},
                "profiles":{"mini":["internet"]},
                "profileAppOverrides":{"mini":{"internet":{"freetube":false}}},
                "futureField":{"new":"value"}}"#,
        )
        .unwrap();
        assert!(!catalog.profile_app_default("mini", "internet", "freetube"));
        assert!(catalog.knows_override("internet.apps.freetube.enable"));
        assert!(catalog.knows_override("internet.enable"));
        assert!(!catalog.knows_override("internet.apps.nope.enable"));
        assert!(!catalog.knows_override("internet.apps.freetube"));
    }

    #[test]
    fn apps_by_section_keeps_declared_order_and_unsectioned_first() {
        let catalog = Catalog::parse(
            r#"{"profiles":{},"groups":{"g":{"label":"Gaming",
                "sections":[{"id":"wheels","label":"Racing wheels"},{"id":"empty","label":"Empty"},
                            {"id":"overlays","label":"Overlays"}],
                "apps":{"a-overlay":{"label":"MangoHud","section":"overlays"},
                        "b-wheel":{"label":"Fanatec","section":"wheels"},
                        "c-plain":{"label":"Steam"},
                        "d-typo":{"label":"Wine","section":"unknown"}}}}}"#,
        )
        .unwrap();
        let layout: Vec<(Option<String>, Vec<&str>)> = catalog.groups["g"]
            .apps_by_section()
            .into_iter()
            .map(|(h, apps)| {
                (
                    h.map(|l| l.msgid().to_owned()),
                    apps.into_iter().map(|(k, _)| k.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            layout,
            vec![
                (None, vec!["c-plain", "d-typo"]),
                (Some("Racing wheels".to_string()), vec!["b-wheel"]),
                (Some("Overlays".to_string()), vec!["a-overlay"]),
            ]
        );
    }
}
