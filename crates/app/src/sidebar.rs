//! Barre latérale : ordre, groupes et recherche, à partir des seuls
//! descripteurs du registre (spec §3.1, §4.7). Fonctions pures.

use gettextrs::gettext;
use glfos_panel_api::{PanelDescriptor, PanelGroup};

/// Rang d'affichage d'un groupe (Système, Réseau, Matériel, §3.1).
fn group_rank(group: PanelGroup) -> u8 {
    match group {
        PanelGroup::System => 0,
        PanelGroup::Network => 1,
        PanelGroup::Hardware => 2,
    }
}

/// Titre traduit d'un groupe.
pub fn group_title(group: PanelGroup) -> String {
    match group {
        PanelGroup::System => gettext("System"),
        PanelGroup::Network => gettext("Network"),
        PanelGroup::Hardware => gettext("Hardware"),
    }
}

/// Indices des panneaux dans l'ordre d'affichage : groupe, puis `order`,
/// puis identifiant.
pub fn display_order(descriptors: &[&PanelDescriptor]) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..descriptors.len()).collect();
    indices.sort_by_key(|&i| {
        let d = descriptors[i];
        (group_rank(d.group), d.order, d.id)
    });
    indices
}

/// Normalise un texte pour la recherche : minuscules, sans accents courants.
pub fn normalize(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

/// Vrai si le panneau correspond à la recherche : chaque mot de la requête
/// apparaît dans le titre ou un mot-clé (traduits ou d'origine, §3.1).
pub fn matches(query: &str, descriptor: &PanelDescriptor) -> bool {
    let words: Vec<String> = normalize(query)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if words.is_empty() {
        return true;
    }
    let mut haystack = vec![
        normalize(descriptor.title),
        normalize(&gettext(descriptor.title)),
        normalize(descriptor.id),
    ];
    for keyword in descriptor.keywords {
        haystack.push(normalize(keyword));
        haystack.push(normalize(&gettext(*keyword)));
    }
    words
        .iter()
        .all(|word| haystack.iter().any(|h| h.contains(word.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn desc(
        id: &'static str,
        title: &'static str,
        group: PanelGroup,
        order: u16,
    ) -> PanelDescriptor {
        PanelDescriptor {
            id,
            title,
            icon_name: "x-symbolic",
            group,
            order,
            keywords: &["samba", "Partage"],
            managed_files: &[],
            legacy_files: &[],
            data_version: 1,
        }
    }

    #[test]
    fn order_by_group_then_order_then_id() {
        let a = desc("disks", "Disks", PanelGroup::Hardware, 10);
        let b = desc("firewall", "Firewall", PanelGroup::Network, 10);
        let c = desc("about", "About", PanelGroup::System, 30);
        let d = desc("users", "Users", PanelGroup::System, 20);
        let e = desc("aaa", "Aaa", PanelGroup::System, 20);
        let all = [&a, &b, &c, &d, &e];
        let ids: Vec<_> = display_order(&all).iter().map(|&i| all[i].id).collect();
        assert_eq!(ids, ["aaa", "users", "about", "firewall", "disks"]);
    }

    #[test]
    fn search_by_title_keywords_and_accents() {
        let d = desc("network-shares", "Network Shares", PanelGroup::Network, 20);
        assert!(matches("", &d));
        assert!(matches("network", &d));
        assert!(matches("SAMBA", &d));
        assert!(matches("partage", &d));
        assert!(matches("partagé", &d));
        assert!(matches("net shares", &d));
        assert!(!matches("firewall", &d));
        assert!(!matches("network firewall", &d));
    }
}
