//! Aides privées sur le texte source : lignes, indentation, remplacements par
//! plages d'octets. Les modifications de fichiers existants passent toutes
//! par [`apply_edits`], qui ne touche à rien hors des plages données.

use std::ops::Range;

/// Remplacement d'une plage d'octets du texte source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl Edit {
    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        Edit {
            range: at..at,
            text: text.into(),
        }
    }

    pub fn delete(range: Range<usize>) -> Self {
        Edit {
            range,
            text: String::new(),
        }
    }
}

/// Applique des remplacements disjoints (dans n'importe quel ordre). Deux
/// insertions au même point gardent leur ordre d'arrivée.
pub(crate) fn apply_edits(src: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|e| (e.range.start, e.range.end));
    let mut out = String::with_capacity(src.len() + 128);
    let mut pos = 0;
    for edit in edits {
        // Les plages viennent de l'arbre syntaxique : disjointes et sur des
        // frontières de caractères. On ignore par prudence une plage qui
        // chevaucherait la précédente au lieu de paniquer.
        if edit.range.start < pos {
            continue;
        }
        out.push_str(&src[pos..edit.range.start]);
        out.push_str(&edit.text);
        pos = edit.range.end;
    }
    out.push_str(&src[pos..]);
    out
}

/// Vrai pour tout caractère qui termine une ligne pour Nix ou pour un
/// éditeur : `\n`, `\r`, NEL, séparateurs de ligne et de paragraphe
/// Unicode, tabulation verticale et saut de page.
pub(crate) fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// Lignes d'un texte libre destiné à un commentaire `#` : coupe sur toute
/// fin de ligne (`\r\n` compte pour une seule) et remplace les autres
/// caractères de contrôle par une espace.
pub(crate) fn comment_lines(text: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if is_line_break(c) {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            lines.push(String::new());
        } else if let Some(line) = lines.last_mut() {
            line.push(if c.is_control() && c != '\t' { ' ' } else { c });
        }
    }
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// Début de la ligne qui contient `offset`.
pub(crate) fn line_start(src: &str, offset: usize) -> usize {
    src[..offset].rfind('\n').map_or(0, |i| i + 1)
}

/// Fin de la ligne qui contient `offset`, **après** son `\n` (ou fin du texte).
pub(crate) fn line_end(src: &str, offset: usize) -> usize {
    src[offset..]
        .find('\n')
        .map_or(src.len(), |i| offset + i + 1)
}

/// Indentation (espaces et tabulations) de la ligne qui contient `offset`.
pub(crate) fn indent_at(src: &str, offset: usize) -> &str {
    let start = line_start(src, offset);
    let line = &src[start..];
    let len = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..len]
}

/// Vrai si `s` ne contient que des espaces horizontaux.
pub(crate) fn is_blank(s: &str) -> bool {
    s.chars().all(|c| c == ' ' || c == '\t' || c == '\r')
}

/// Vrai si `s` (fin de ligne, sans son `\n`) n'est fait que d'espaces,
/// éventuellement suivis d'un commentaire `#`.
fn is_blank_or_comment(s: &str) -> bool {
    let t = s.trim_start_matches([' ', '\t']);
    t.is_empty() || t == "\r" || t.starts_with('#')
}

/// Plage à supprimer pour retirer l'élément `range` :
/// - s'il est seul sur sa ligne (hors espaces et commentaire de fin de
///   ligne), la ligne entière, `\n` compris ;
/// - sinon l'élément et les espaces qui le précèdent (ou, s'il n'y en a pas,
///   ceux qui le suivent).
pub(crate) fn removal_range(src: &str, range: Range<usize>) -> Range<usize> {
    let ls = line_start(src, range.start);
    let le = line_end(src, range.end);
    let rest = src[range.end..le].trim_end_matches('\n');
    if is_blank(&src[ls..range.start]) && is_blank_or_comment(rest) {
        return ls..le;
    }
    let before = &src[..range.start];
    let ws_before = before.len() - before.trim_end_matches([' ', '\t']).len();
    if ws_before > 0 && range.start - ws_before > ls {
        return range.start - ws_before..range.end;
    }
    let after = &src[range.end..];
    let ws_after = after.len() - after.trim_start_matches([' ', '\t']).len();
    range.start..range.end + ws_after
}

/// Ligne et colonne (à partir de 1, colonne en caractères) d'un décalage.
pub(crate) fn line_col(src: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(src.len());
    let before = &src[..offset];
    let line = before.matches('\n').count() + 1;
    let col = before[line_start(src, offset)..].chars().count() + 1;
    (line, col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_keep_everything_else() {
        let src = "abc def ghi";
        let out = apply_edits(src, vec![Edit::delete(4..8), Edit::insert(0, ">")]);
        assert_eq!(out, ">abc ghi");
    }

    #[test]
    fn removal_of_a_lone_line() {
        let src = "[\n  ./a.nix # note\n  ./b.nix\n]";
        let start = src.find("./a").unwrap_or(0);
        let r = removal_range(src, start..start + 7);
        assert_eq!(&src[r], "  ./a.nix # note\n");
    }

    #[test]
    fn removal_inside_a_line() {
        let src = "[ ./a.nix ./b.nix ]";
        let r = removal_range(src, 10..17);
        assert_eq!(apply_edits(src, vec![Edit::delete(r)]), "[ ./a.nix ]");
        let src = "[./a.nix ./b.nix]";
        let r = removal_range(src, 1..8);
        assert_eq!(apply_edits(src, vec![Edit::delete(r)]), "[./b.nix]");
    }

    #[test]
    fn positions() {
        assert_eq!(line_col("ab\ncé\nd", 6), (2, 3));
        assert_eq!(indent_at("x\n\t  y", 5), "\t  ");
    }
}
