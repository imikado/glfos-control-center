//! Domaine de la fonctionnalité `hostname` : nom de la machine, validation en
//! direct avec le motif publié par le catalogue. **Sans E/S** (§4.1, §4.8).
//!
//! Le nom finit dans du Nix et dans `networking.hostName` : la validation est
//! une liste blanche (`[a-z0-9-]`, 1 à 63 caractères, ni tiret en tête ni en
//! queue). Elle est appliquée deux fois : par le motif du catalogue
//! (`TextSetting::accepts`) et par la règle stricte de `glfos-customized`.

use std::sync::Arc;

use glfos_customized::accounts::is_hostname;
use glfos_customized::AdvancedCatalog;

/// Ce qui ne va pas dans un nom saisi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// Vide.
    Empty,
    /// Hors du motif : minuscules, chiffres et tirets, 63 caractères au plus,
    /// sans tiret en tête ni en queue.
    Pattern,
}

impl Problem {
    /// Message (msgid) affiché sous la ligne.
    pub fn message(self) -> &'static str {
        match self {
            Problem::Empty => "Enter a computer name",
            Problem::Pattern => {
                "Use lowercase letters, digits and hyphens only, up to 63 characters, not starting or ending with a hyphen"
            }
        }
    }
}

/// Nom de la machine : valeur stockée à l'ouverture, valeur choisie, nom
/// défini par `configuration.nix`.
#[derive(Debug, Clone, Default)]
pub struct HostnameChoice {
    catalog: Option<Arc<AdvancedCatalog>>,
    /// Identifiant de l'entrée `text` du catalogue (`None` : pas d'entrée).
    entry_id: Option<String>,
    loaded: Option<String>,
    stored: Option<String>,
    machine_name: Option<String>,
    draft_problem: Option<Problem>,
    locked: Option<String>,
}

impl HostnameChoice {
    /// Charge les valeurs lues. `stored` : valeur de l'entrée dans l'état
    /// durable, ne gardée que si elle suit le motif.
    pub fn load(
        &mut self,
        catalog: Option<Arc<AdvancedCatalog>>,
        stored: Option<String>,
        machine_name: Option<String>,
        locked: Option<String>,
    ) {
        self.entry_id = catalog
            .as_ref()
            .and_then(|c| c.text_entry())
            .map(|(entry, _)| entry.id.clone());
        self.catalog = catalog;
        let stored = stored.filter(|name| self.accepts(name));
        self.loaded = stored.clone();
        self.stored = stored;
        self.machine_name = machine_name;
        self.draft_problem = None;
        self.locked = locked;
    }

    /// Oublie tout.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    fn accepts(&self, text: &str) -> bool {
        is_hostname(text)
            && self
                .catalog
                .as_ref()
                .and_then(|c| c.text_entry())
                .is_some_and(|(_, setting)| setting.accepts(text))
    }

    /// Le nom peut être choisi : le catalogue publie l'entrée et aucun
    /// fichier incompris ne bloque l'écriture.
    pub fn is_editable(&self) -> bool {
        self.entry_id.is_some() && self.locked.is_none()
    }

    /// Raison pour laquelle le nom est verrouillé.
    pub fn locked_reason(&self) -> Option<&str> {
        self.locked.as_deref()
    }

    /// Identifiant de l'entrée du catalogue.
    pub fn entry_id(&self) -> Option<&str> {
        self.entry_id.as_deref()
    }

    /// Valeur choisie (écrite dans la région persistante).
    pub fn stored(&self) -> Option<&str> {
        self.stored.as_deref()
    }

    /// Valeur choisie à l'ouverture.
    pub fn loaded(&self) -> Option<&str> {
        self.loaded.as_deref()
    }

    /// Nom défini par `configuration.nix`.
    pub fn machine_name(&self) -> Option<&str> {
        self.machine_name.as_deref()
    }

    /// Nom affiché : celui choisi, sinon celui de `configuration.nix`.
    pub fn shown(&self) -> Option<&str> {
        self.stored().or_else(|| self.machine_name())
    }

    /// Cas d'usage : saisie du nom. Retenue si elle suit le motif ; sinon le
    /// problème est mémorisé (il bloque l'application) et la dernière valeur
    /// valide reste. Le nom de `configuration.nix`, jamais choisi, n'est pas
    /// un choix : il n'est pas écrit, même hors motif (l'installateur pose
    /// `GLF-OS`).
    pub fn set(&mut self, text: &str) -> Option<Problem> {
        if !self.is_editable() {
            return None;
        }
        if self.loaded.is_none() && self.machine_name.as_deref() == Some(text) {
            self.stored = None;
            self.draft_problem = None;
            return None;
        }
        if text.is_empty() {
            self.draft_problem = Some(Problem::Empty);
        } else if self.accepts(text) {
            self.stored = Some(text.to_owned());
            self.draft_problem = None;
        } else {
            self.draft_problem = Some(Problem::Pattern);
        }
        self.draft_problem
    }

    /// Problème d'un texte, sans rien changer (validation en direct).
    pub fn check(&self, text: &str) -> Option<Problem> {
        if text.is_empty() {
            Some(Problem::Empty)
        } else if self.accepts(text) {
            None
        } else {
            Some(Problem::Pattern)
        }
    }

    /// Saisie abandonnée (page masquée) : la dernière valeur valide reste.
    pub fn forget_invalid(&mut self) {
        self.draft_problem = None;
    }

    /// Problème de la saisie en cours.
    pub fn problem(&self) -> Option<Problem> {
        self.draft_problem
    }

    /// Le nom choisi change.
    pub fn changed(&self) -> bool {
        self.stored != self.loaded
    }

    /// Revient à la valeur chargée.
    pub fn discard(&mut self) {
        self.stored = self.loaded.clone();
        self.draft_problem = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Arc<AdvancedCatalog> {
        let json = include_str!("../../demo/advanced.json");
        Arc::new(AdvancedCatalog::parse(json).unwrap().0)
    }

    fn choice(stored: Option<&str>, machine: Option<&str>) -> HostnameChoice {
        let mut choice = HostnameChoice::default();
        choice.load(
            Some(catalog()),
            stored.map(str::to_owned),
            machine.map(str::to_owned),
            None,
        );
        choice
    }

    #[test]
    fn the_published_pattern_is_enforced_live() {
        let mut c = choice(None, Some("GLF-OS"));
        for good in ["glf-laptop", "a", &"a".repeat(63)] {
            assert_eq!(c.set(good), None, "{good}");
            assert_eq!(c.stored(), Some(good));
        }
        for bad in [
            "Glf",
            "-a",
            "a-",
            "a_b",
            "",
            "a b",
            "a\nb",
            "${x}",
            "a\"b",
            "é",
            "a.b",
            &"a".repeat(64),
        ] {
            assert!(c.set(bad).is_some(), "{bad:?}");
            assert_eq!(c.stored().map(str::len), Some(63), "last valid value kept");
        }
        assert!(c.problem().is_some());
        c.forget_invalid();
        assert!(c.problem().is_none());
    }

    #[test]
    fn the_installed_name_is_not_a_choice() {
        let mut c = choice(None, Some("GLF-OS"));
        assert_eq!(c.set("GLF-OS"), None);
        assert_eq!(c.stored(), None);
        assert!(!c.changed());
        assert_eq!(c.shown(), Some("GLF-OS"));
        c.set("salon");
        assert!(c.changed());
        c.discard();
        assert_eq!(c.shown(), Some("GLF-OS"));
    }

    #[test]
    fn a_stored_value_outside_the_pattern_is_not_kept() {
        let c = choice(Some("Bad Name"), None);
        assert_eq!(c.stored(), None);
    }

    #[test]
    fn nothing_is_editable_without_the_catalog_entry_or_when_locked() {
        let mut c = HostnameChoice::default();
        c.load(None, None, Some("glf".into()), None);
        assert!(!c.is_editable());
        assert_eq!(c.set("salon"), None);
        assert_eq!(c.stored(), None);
        let mut c = HostnameChoice::default();
        c.load(Some(catalog()), None, None, Some("locked".into()));
        assert!(!c.is_editable());
        assert_eq!(c.locked_reason(), Some("locked"));
    }
}
