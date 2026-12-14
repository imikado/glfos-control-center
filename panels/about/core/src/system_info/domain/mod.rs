//! Domaine de la fonctionnalité `system-info` : lecture de `os-release` et
//! des liens de génération. Sans E/S : les contenus sont donnés par
//! l'infrastructure.

use std::collections::BTreeMap;

/// Champs `CLÉ=valeur` de `os-release` (valeur éventuellement entre guillemets).
pub fn parse_os_release(content: &str) -> BTreeMap<String, String> {
    content
        .lines()
        .filter_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            if key.is_empty() || key.starts_with('#') {
                return None;
            }
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            Some((key.to_owned(), value.replace("\\\"", "\"")))
        })
        .collect()
}

/// Numéro de la génération dont le lien (`system-<N>-link`) pointe sur la
/// génération active. `links` : (nom du lien, cible).
pub fn current_generation(active: &str, links: &[(String, String)]) -> Option<u32> {
    links
        .iter()
        .filter(|(_, target)| target == active)
        .filter_map(|(name, _)| {
            name.strip_prefix("system-")?
                .strip_suffix("-link")?
                .parse::<u32>()
                .ok()
        })
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release_fields_are_unquoted() {
        let fields =
            parse_os_release("NAME=\"GLF-OS\"\nVERSION_ID=\"26.11\"\n# x=y\nBUILD_ID=abc\n\nBAD\n");
        assert_eq!(fields.get("NAME").map(String::as_str), Some("GLF-OS"));
        assert_eq!(fields.get("VERSION_ID").map(String::as_str), Some("26.11"));
        assert_eq!(fields.get("BUILD_ID").map(String::as_str), Some("abc"));
        assert!(!fields.contains_key("BAD") && !fields.contains_key("# x"));
    }

    #[test]
    fn the_active_generation_is_found_by_its_target() {
        let links = vec![
            (
                "system-41-link".to_owned(),
                "/nix/store/a-system".to_owned(),
            ),
            (
                "system-42-link".to_owned(),
                "/nix/store/b-system".to_owned(),
            ),
            ("system-x-link".to_owned(), "/nix/store/b-system".to_owned()),
            ("other".to_owned(), "/nix/store/b-system".to_owned()),
        ];
        assert_eq!(current_generation("/nix/store/b-system", &links), Some(42));
        assert_eq!(current_generation("/nix/store/z", &links), None);
    }
}
