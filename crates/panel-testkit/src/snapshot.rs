//! Snapshots du Nix et du JSON générés (spec §8.2, « Génération Nix ») et
//! comparaison avec les résultats de caractérisation des anciennes
//! applications (`tests/corpus/expected/legacy/`).
//!
//! Réglages communs ([`settings`]) : les empreintes SHA-256, les dates et la
//! version du générateur sont masquées, pour qu'un snapshot ne change pas à
//! chaque version du Control Center.
//!
//! ```ignore
//! #[test]
//! fn firewall_nix() {
//!     let nix = generate(&rules());
//!     glfos_panel_testkit::assert_nix_snapshot!("custom-mixed", nix);
//! }
//! ```
//!
//! Les snapshots sont écrits par `insta` dans `tests/snapshots/` de la crate
//! appelante (relecture : `cargo insta review`, COMMON §5).

use crate::corpus::{self, CorpusError};

/// Masque d'une empreinte SHA-256.
pub const SHA256_MASK: &str = "[sha256]";
/// Masque d'une date.
pub const DATE_MASK: &str = "[date]";
/// Masque de la version du générateur.
pub const GENERATOR_MASK: &str = "glfos-control-center [version]";

/// Réglages `insta` communs : masquage des empreintes, des dates et de la
/// version du générateur ; pas de chemin de fichier source dans l'en-tête.
pub fn settings() -> insta::Settings {
    let mut s = insta::Settings::clone_current();
    s.set_prepend_module_to_snapshot(false);
    s.set_omit_expression(true);
    s.add_filter(r"\b[0-9a-f]{64}\b", SHA256_MASK);
    s.add_filter(
        r"\b\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:?\d{2})?\b",
        DATE_MASK,
    );
    s.add_filter(
        r"glfos-control-center \d+\.\d+\.\d+[0-9A-Za-z.+-]*",
        GENERATOR_MASK,
    );
    s
}

/// Applique à `text` les mêmes masques que [`settings`] (pour une
/// comparaison sans `insta`).
pub fn redact(text: &str) -> String {
    let out = mask_runs(
        text,
        64,
        |c| c.is_ascii_digit() || ('a'..='f').contains(&c),
        SHA256_MASK,
    );
    let out = mask_dates(&out);
    mask_generator(&out)
}

/// Remplace chaque suite d'exactement `len` caractères acceptés par `accept`
/// (bornée par des caractères non alphanumériques) par `mask`.
fn mask_runs(text: &str, len: usize, accept: impl Fn(char) -> bool, mask: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let boundary_before = i == 0 || !chars[i - 1].is_ascii_alphanumeric();
        if boundary_before && accept(chars[i]) {
            let mut j = i;
            while j < chars.len() && accept(chars[j]) {
                j += 1;
            }
            let boundary_after = j == chars.len() || !chars[j].is_ascii_alphanumeric();
            if j - i == len && boundary_after {
                out.push_str(mask);
            } else {
                out.extend(&chars[i..j]);
            }
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn mask_dates(text: &str) -> String {
    // AAAA-MM-JJ[T ]hh:mm:ss, suivi éventuellement de fractions et d'un fuseau.
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let digit = |b: u8| b.is_ascii_digit();
    while i < bytes.len() {
        let rest = &bytes[i..];
        let is_date = rest.len() >= 19
            && rest[..4].iter().all(|b| digit(*b))
            && rest[4] == b'-'
            && rest[5..7].iter().all(|b| digit(*b))
            && rest[7] == b'-'
            && rest[8..10].iter().all(|b| digit(*b))
            && (rest[10] == b'T' || rest[10] == b' ')
            && rest[11..13].iter().all(|b| digit(*b))
            && rest[13] == b':'
            && rest[14..16].iter().all(|b| digit(*b))
            && rest[16] == b':'
            && rest[17..19].iter().all(|b| digit(*b));
        if is_date && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let mut j = i + 19;
            if j < bytes.len() && bytes[j] == b'.' {
                j += 1;
                while j < bytes.len() && digit(bytes[j]) {
                    j += 1;
                }
            }
            if j < bytes.len() && bytes[j] == b'Z' {
                j += 1;
            } else if j + 3 <= bytes.len()
                && (bytes[j] == b'+' || bytes[j] == b'-')
                && digit(bytes[j + 1])
                && digit(bytes[j + 2])
            {
                // Fuseau ±hh, ±hhmm ou ±hh:mm.
                j += 3;
                if j < bytes.len() && bytes[j] == b':' {
                    j += 1;
                }
                let minutes = bytes[j..].iter().take(2).take_while(|b| digit(**b)).count();
                j += minutes;
            }
            out.push_str(DATE_MASK);
            i = j;
        } else {
            // Recopie d'un caractère UTF-8 complet.
            let ch = text[i..].chars().next().unwrap_or('\u{fffd}');
            out.push(ch);
            i += ch.len_utf8().max(1);
        }
    }
    out
}

fn mask_generator(text: &str) -> String {
    const PREFIX: &str = "glfos-control-center ";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(PREFIX) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + PREFIX.len()..];
        let version_len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-')))
            .unwrap_or(after.len());
        let version = &after[..version_len];
        if version.split('.').take(3).count() == 3
            && version.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            out.push_str(GENERATOR_MASK);
            rest = &after[version_len..];
        } else {
            out.push_str(PREFIX);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Snapshot d'un Nix (ou JSON) généré, avec les réglages communs.
///
/// `assert_nix_snapshot!("nom", contenu)` : le snapshot est
/// `tests/snapshots/<nom>.snap` de la crate qui appelle.
#[macro_export]
macro_rules! assert_nix_snapshot {
    ($name:expr, $content:expr $(,)?) => {
        $crate::snapshot::settings().bind(|| {
            $crate::insta::assert_snapshot!($name, $content);
        })
    };
}

/// Forme normalisée d'un fichier Nix pour une comparaison « même contenu » :
/// commentaires de ligne retirés, espaces de début et de fin de ligne
/// retirés, lignes vides retirées. Sert à comparer le Nix du Control Center à
/// celui d'une ancienne application, dont les en-têtes et l'indentation
/// diffèrent.
pub fn normalize_nix(source: &str) -> String {
    source
        .lines()
        .map(|line| {
            let line = strip_line_comment(line);
            line.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Retire un commentaire `# …` hors chaîne `"…"`.
fn strip_line_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match c {
            '\\' if in_string => escaped = !escaped,
            '"' if !escaped => in_string = !in_string,
            '#' if !in_string => return &line[..i],
            _ => escaped = false,
        }
        if c != '\\' {
            escaped = false;
        }
    }
    line
}

/// Résultat d'une comparaison avec une ancienne application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyComparison {
    /// Même contenu (après normalisation).
    Same,
    /// Contenus différents : première ligne normalisée qui diffère.
    Different {
        /// Ligne attendue (ancienne application).
        legacy: String,
        /// Ligne produite par le Control Center.
        actual: String,
    },
}

/// Compare `actual` au texte produit par une ancienne application
/// (`expected/legacy/<app>/<rel>`, champ `pointer`), après [`normalize_nix`].
///
/// ```ignore
/// let cmp = compare_with_legacy("nix-firewall-mngt", "generate/custom-mixed.json",
///     "/generated_nix", &generated)?;
/// assert_eq!(cmp, LegacyComparison::Same);
/// ```
pub fn compare_with_legacy(
    app: &str,
    rel: &str,
    pointer: &str,
    actual: &str,
) -> Result<LegacyComparison, CorpusError> {
    let legacy = corpus::legacy_text(app, rel, pointer)?;
    Ok(compare_normalized(&legacy, actual))
}

/// Compare deux textes Nix après [`normalize_nix`].
pub fn compare_normalized(legacy: &str, actual: &str) -> LegacyComparison {
    let (a, b) = (normalize_nix(legacy), normalize_nix(actual));
    if a == b {
        return LegacyComparison::Same;
    }
    let mut la = a.lines();
    let mut lb = b.lines();
    loop {
        match (la.next(), lb.next()) {
            (Some(x), Some(y)) if x == y => continue,
            (x, y) => {
                return LegacyComparison::Different {
                    legacy: x.unwrap_or("<end>").to_owned(),
                    actual: y.unwrap_or("<end>").to_owned(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn redaction() {
        let text = format!(
            "{{\"sha256\": \"{SHA}\", \"generator\": \"glfos-control-center 0.1.0\", \"at\": \"2026-12-13T10:00:00Z\", \"short\": \"abc\", \"x\": \"{SHA}0\"}}"
        );
        let out = redact(&text);
        assert!(out.contains("\"sha256\": \"[sha256]\""));
        assert!(out.contains("\"glfos-control-center [version]\""));
        assert!(out.contains("\"at\": \"[date]\""));
        assert!(out.contains("\"short\": \"abc\""));
        assert!(
            out.contains(&format!("{SHA}0")),
            "65 hex digits are not a sha256"
        );
        assert_eq!(redact("2026-12-13 10:00:00+01:00 é"), "[date] é");
        assert_eq!(redact("glfos-control-center ui"), "glfos-control-center ui");
    }

    #[test]
    fn insta_settings_mask_the_same_things() {
        let text = format!("sha {SHA}\nby glfos-control-center 1.2.3\non 2026-12-13T10:00:00Z\n");
        settings().bind(|| {
            insta::assert_snapshot!("redaction", text);
        });
    }

    #[test]
    fn normalization_ignores_comments_and_layout() {
        let legacy = "# Fichier genere\n{ lib, ... }:\n\n{\n  a   = \"x # pas un commentaire\";\n    b = 1; # fin\n}\n";
        let ours = "# glfos-control-center: panel=x version=1\n{ lib, ... }:\n{\n  a = \"x # pas un commentaire\";\n  b = 1;\n}";
        assert_eq!(compare_normalized(legacy, ours), LegacyComparison::Same);
        assert_eq!(
            compare_normalized(legacy, "{ lib, ... }:\n{\n  a = 2;\n}"),
            LegacyComparison::Different {
                legacy: "a = \"x # pas un commentaire\";".into(),
                actual: "a = 2;".into(),
            }
        );
        assert_eq!(
            strip_line_comment(r##"a = "\"#"; # x"##),
            r##"a = "\"#"; "##
        );
    }

    #[test]
    fn compare_with_legacy_output() {
        if corpus::require("compare_with_legacy_output").is_none() {
            return;
        }
        let legacy = corpus::legacy_text(
            "nix-firewall-mngt",
            "generate/custom-mixed.json",
            "/generated_nix",
        )
        .unwrap();
        let reformatted = legacy.replace("  ", "    ");
        assert_eq!(
            compare_with_legacy(
                "nix-firewall-mngt",
                "generate/custom-mixed.json",
                "/generated_nix",
                &reformatted
            )
            .unwrap(),
            LegacyComparison::Same
        );
    }
}
