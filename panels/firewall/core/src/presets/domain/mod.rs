//! Domaine de la fonctionnalité `presets` : le catalogue de presets (des
//! **données**, `../catalog.json`, pas du code) et la reconnaissance des
//! presets dans une liste de règles. Sans E/S.
//!
//! Ajouter un preset : une entrée dans `catalog.json`, rien d'autre.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::shared::{PortSpec, Protocol, Rule};

const CATALOG_JSON: &str = include_str!("../catalog.json");

/// Un preset : une règle toute faite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    /// Identifiant stable (enregistré dans `settings.json`).
    pub id: String,
    /// Nom de la règle créée.
    pub name: String,
    /// Protocole.
    pub protocol: Protocol,
    /// Ports.
    pub ports: PortSpec,
}

impl Preset {
    /// La règle que crée ce preset.
    pub fn to_rule(&self) -> Rule {
        Rule::new(self.name.clone(), self.protocol, self.ports.clone())
    }
}

/// Une catégorie de presets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    /// Identifiant stable.
    pub id: String,
    /// Titre (msgid gettext).
    pub title: String,
    /// Presets de la catégorie.
    pub presets: Vec<Preset>,
}

/// Le catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    /// Catégories, dans l'ordre d'affichage.
    pub categories: Vec<Category>,
}

impl Catalog {
    /// Tous les presets, catégories à la suite.
    pub fn all(&self) -> impl Iterator<Item = &Preset> {
        self.categories.iter().flat_map(|c| c.presets.iter())
    }

    /// Un preset par son identifiant.
    pub fn find(&self, id: &str) -> Option<&Preset> {
        self.all().find(|p| p.id == id)
    }
}

/// Le catalogue embarqué.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        // Invariant : le JSON est embarqué à la compilation et vérifié par le
        // test `embedded_catalog_is_valid`.
        serde_json::from_str(CATALOG_JSON).unwrap_or(Catalog {
            categories: Vec::new(),
        })
    })
}

/// Une règle active ouvre-t-elle ce port (ou cette plage entière) pour ce
/// protocole ?
fn covers(rule: &Rule, tcp: bool, wanted: &PortSpec) -> bool {
    let right_protocol = if tcp {
        rule.protocol.has_tcp()
    } else {
        rule.protocol.has_udp()
    };
    if !rule.enabled || !right_protocol {
        return false;
    }
    match (wanted, &rule.ports) {
        (PortSpec::Range(a, b), PortSpec::Range(ra, rb)) => ra <= a && b <= rb,
        (PortSpec::Range(..), _) => false,
        (PortSpec::Single(p), PortSpec::Range(ra, rb)) => (*ra..=*rb).contains(p),
        (PortSpec::Single(p), other) => other.singles().contains(p),
        (PortSpec::Multiple(_), _) => false,
    }
}

/// Le preset est-il déjà présent ? Vrai si ses ports sont ouverts, pour
/// chaque protocole qu'il demande, par les règles actives (quel que soit
/// leur nom : reconnaissance par les ports, F9).
pub fn is_present(preset: &Preset, rules: &[Rule]) -> bool {
    let needs = |tcp: bool| {
        let wanted = if tcp {
            preset.protocol.has_tcp()
        } else {
            preset.protocol.has_udp()
        };
        !wanted
            || match &preset.ports {
                PortSpec::Multiple(list) => list
                    .iter()
                    .all(|p| rules.iter().any(|r| covers(r, tcp, &PortSpec::Single(*p)))),
                single_or_range => rules.iter().any(|r| covers(r, tcp, single_or_range)),
            }
    };
    needs(true) && needs(false)
}

/// Identifiants des presets présents dans `rules`.
pub fn recognize(rules: &[Rule]) -> Vec<String> {
    catalog()
        .all()
        .filter(|p| is_present(p, rules))
        .map(|p| p.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_is_valid() {
        let catalog = catalog();
        assert_eq!(catalog.categories.len(), 3);
        assert_eq!(catalog.all().count(), 11);
        let mut ids: Vec<_> = catalog.all().map(|p| p.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 11, "identifiants uniques");
        assert!(catalog.all().all(|p| p.ports.check().is_ok()));
        assert_eq!(catalog.find("ssh").map(|p| p.name.as_str()), Some("SSH"));
    }

    #[test]
    fn recognition_is_by_ports_not_by_name() {
        let ssh = Rule::new("Remote login", Protocol::Tcp, PortSpec::Single(22));
        assert_eq!(recognize(std::slice::from_ref(&ssh)), ["ssh"]);
        let mut off = ssh;
        off.enabled = false;
        assert!(recognize(&[off]).is_empty());

        // HTTP / HTTPS : les deux ports, en règles séparées.
        let http = Rule::new("a", Protocol::Tcp, PortSpec::Single(80));
        let https = Rule::new("b", Protocol::Tcp, PortSpec::Single(443));
        assert!(recognize(std::slice::from_ref(&http)).is_empty());
        assert_eq!(recognize(&[http, https]), ["http-https"]);
    }

    #[test]
    fn both_presets_need_tcp_and_udp() {
        let tcp = Rule::new("t", Protocol::Tcp, PortSpec::Range(1714, 1764));
        assert!(recognize(std::slice::from_ref(&tcp)).is_empty());
        let udp = Rule::new("u", Protocol::Udp, PortSpec::Range(1714, 1764));
        assert_eq!(recognize(&[tcp, udp]), ["kde-connect"]);
        let both = Rule::new("big", Protocol::Both, PortSpec::Range(1000, 2000));
        assert_eq!(recognize(&[both]), ["kde-connect"]);
    }
}
