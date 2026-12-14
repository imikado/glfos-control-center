//! Domaine de la fonctionnalité `interfaces` : interfaces réseau de
//! confiance (`networking.firewall.trustedInterfaces`), sans E/S.

use glfos_panel_api::ValidationError;
use serde::{Deserialize, Serialize};

/// Longueur maximale d'un nom d'interface Linux (`IFNAMSIZ` - 1).
pub const MAX_NAME_LEN: usize = 15;

/// Interfaces proposées à l'ajout : nom, description (msgid gettext).
pub const SUGGESTIONS: &[(&str, &str)] = &[
    ("docker0", "Docker"),
    ("virbr0", "Libvirt / QEMU"),
    ("br0", "Network bridge"),
];

/// Section `interfaces` de `settings.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterfacesSettings {
    /// Interfaces de confiance, dans l'ordre d'ajout.
    #[serde(default)]
    pub trusted: Vec<String>,
}

fn error(text: &str) -> ValidationError {
    ValidationError::new(text).at("interfaces", "name")
}

/// Valide un nom d'interface. NixOS réinjecte le nom, **sans guillemets**,
/// dans le script iptables exécuté en root : seule une liste blanche passe.
///
/// - 1 à 15 **octets**, caractères ASCII `[A-Za-z0-9_.+-]` ;
/// - ni `.` ni `..` ; pas de `-` en tête (iptables le lirait comme une option) ;
/// - `+` seulement en dernière position : c'est le joker d'iptables
///   (`eth+` = toute interface commençant par `eth`), accepté. Un `+` ailleurs
///   n'a pas de sens pour iptables ; le `+` seul (toutes les interfaces) est
///   refusé : ce serait ouvrir le pare-feu en grand.
pub fn validate_name(name: &str) -> Result<(), ValidationError> {
    if name.is_empty() {
        return Err(error("The interface name cannot be empty"));
    }
    if name.len() > MAX_NAME_LEN {
        return Err(error(
            "The interface name is too long (15 characters at most)",
        ));
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '+');
    if !name.chars().all(allowed) {
        return Err(error(
            "The interface name can only contain letters, digits and . _ - +",
        ));
    }
    if name == "." || name == ".." || name.starts_with('-') {
        return Err(error("The interface name is not valid"));
    }
    let body = name.strip_suffix('+').unwrap_or(name);
    if body.is_empty() || body.contains('+') {
        return Err(error(
            "The interface name is not valid (+ is only allowed at the end, after a prefix)",
        ));
    }
    Ok(())
}

/// Valide la liste : chaque nom, sans doublon.
pub fn validate(settings: &InterfacesSettings) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    for (index, name) in settings.trusted.iter().enumerate() {
        if let Err(e) = validate_name(name) {
            errors.push(e);
        } else if settings.trusted[..index].contains(name) {
            errors.push(error("The interface is already trusted"));
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(validate_name("docker0").is_ok());
        assert!(validate_name("br-1234567890ab").is_ok());
        assert!(validate_name("").is_err());
        assert!(validate_name("a b").is_err());
        assert!(validate_name("a\"b").is_err());
        assert!(validate_name("0123456789abcdef").is_err());
    }

    #[test]
    fn hostile_names_are_refused() {
        let emoji = "\u{1F600}".repeat(8);
        let accents = "\u{e9}".repeat(8);
        for bad in [
            "a;reboot;#",
            "`reboot`",
            "x&y",
            "a|b",
            "eth*",
            "a'b",
            "..",
            ".",
            "a:b",
            "-p",
            "a{b}",
            "a#b",
            "a$b",
            "a\\b",
            "a/b",
            "a\0b",
            "a\nb",
            &emoji,
            &accents,
            "a\u{202e}b",
            "a\u{200b}b",
            "+",
            "a+b",
            "++",
            "--x",
            "\u{e9}12345678901234",
        ] {
            assert!(validate_name(bad).is_err(), "{bad:?}");
        }
        assert!(validate_name("eth+").is_ok());
        assert!(validate_name("a.b_c-d").is_ok());
        assert!(validate_name("123456789012345").is_ok());
    }

    proptest::proptest! {
        #[test]
        fn accepted_names_are_safe_for_a_shell(name in "\\PC{0,24}") {
            if validate_name(&name).is_ok() {
                proptest::prop_assert!(name.len() <= MAX_NAME_LEN);
                proptest::prop_assert!(name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_.+-".contains(c)));
                proptest::prop_assert!(!name.starts_with('-') && name != "." && name != "..");
            }
        }

        #[test]
        fn shell_metacharacters_are_refused(
            prefix in "[a-z0-9]{0,6}",
            meta in "[;`&|$(){}<>*?!#'\"\\\\ \n/:\0]",
            suffix in "[a-z0-9]{0,6}",
        ) {
            let name = format!("{prefix}{meta}{suffix}");
            proptest::prop_assert!(validate_name(&name).is_err());
        }
    }

    #[test]
    fn duplicates() {
        let settings = InterfacesSettings {
            trusted: vec!["br0".into(), "br0".into()],
        };
        assert_eq!(validate(&settings).len(), 1);
    }
}
