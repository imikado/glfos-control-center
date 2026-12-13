//! Régions balisées de `customized.nix` (spec §4.5, §4.6), reprises de
//! glf-customizer (`src/infrastructure/nix_writer.rs`).
//!
//! Les marqueurs sont conservés **exactement**, pour rester compatibles avec
//! les systèmes installés, avec glf-update et avec les anciennes versions de
//! glf-customizer (retour arrière) :
//!
//! ```text
//!   # >>> glf-customizer managed >>>
//!   …
//!   # <<< glf-customizer managed <<<
//!   # >>> glf-customizer persistent >>>
//!   …
//!   # <<< glf-customizer persistent <<<
//! ```
//!
//! Comme dans glf-customizer, une ligne est un marqueur si elle **contient**
//! le repère (`>>> glf-customizer managed`…), quelle que soit son
//! indentation. Le repère de la région persistante ne contient pas
//! « glf-customizer managed », que les anciennes versions cherchent avec
//! `contains`. Ce module ne connaît pas le contenu des régions : il est écrit
//! par le panneau Personnalisation.
//!
//! Différence volontaire avec glf-customizer : le texte hors des régions est
//! gardé à l'octet près (fins de ligne `\r\n`, absence de fin de ligne
//! finale), au lieu d'être recomposé ligne par ligne.

use std::ops::Range;

/// Région balisée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegionKind {
    /// Région gérée (`glf-customizer managed`), réécrite à chaque application.
    Managed,
    /// Seconde région (`glf-customizer persistent`), placée juste après la
    /// région gérée ; les anciennes versions la recopient telle quelle.
    Persistent,
}

impl RegionKind {
    /// Ligne d'ouverture écrite (indentée de deux espaces).
    pub const fn begin_line(self) -> &'static str {
        match self {
            RegionKind::Managed => "  # >>> glf-customizer managed >>>",
            RegionKind::Persistent => "  # >>> glf-customizer persistent >>>",
        }
    }

    /// Ligne de fermeture écrite.
    pub const fn end_line(self) -> &'static str {
        match self {
            RegionKind::Managed => "  # <<< glf-customizer managed <<<",
            RegionKind::Persistent => "  # <<< glf-customizer persistent <<<",
        }
    }

    /// Repère cherché dans une ligne d'ouverture.
    pub const fn begin_needle(self) -> &'static str {
        match self {
            RegionKind::Managed => ">>> glf-customizer managed",
            RegionKind::Persistent => ">>> glf-customizer persistent",
        }
    }

    /// Repère cherché dans une ligne de fermeture.
    pub const fn end_needle(self) -> &'static str {
        match self {
            RegionKind::Managed => "<<< glf-customizer managed",
            RegionKind::Persistent => "<<< glf-customizer persistent",
        }
    }
}

/// Position d'une région dans le texte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// Lignes de la région, marqueurs et fin de ligne de fermeture compris.
    pub range: Range<usize>,
    /// Contenu entre les deux marqueurs (lignes entières).
    pub body: Range<usize>,
}

/// Lignes du texte avec leur plage d'octets (fin de ligne comprise).
fn lines(content: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut pos = 0;
    for line in content.split_inclusive('\n') {
        out.push(pos..pos + line.len());
        pos += line.len();
    }
    out
}

/// Cherche une région.
///
/// - Région gérée : première ligne d'ouverture et première ligne de
///   fermeture du fichier, dans l'ordre où elles apparaissent (même règle
///   que `splice` de glf-customizer).
/// - Région persistante : première ligne d'ouverture, puis première ligne de
///   fermeture qui la suit (`bounds` de glf-customizer).
///
/// ```
/// use glfos_nix::regions::{find, RegionKind};
///
/// let src = "{\n  # >>> glf-customizer managed >>>\n  a = 1;\n  # <<< glf-customizer managed <<<\n}\n";
/// let r = find(src, RegionKind::Managed).unwrap();
/// assert_eq!(&src[r.body.clone()], "  a = 1;\n");
/// assert!(find(src, RegionKind::Persistent).is_none());
/// ```
pub fn find(content: &str, kind: RegionKind) -> Option<Region> {
    let lines = lines(content);
    let has = |r: &Range<usize>, needle: &str| content[r.clone()].contains(needle);
    let b = lines.iter().position(|l| has(l, kind.begin_needle()))?;
    let e = match kind {
        RegionKind::Managed => lines.iter().position(|l| has(l, kind.end_needle()))?,
        RegionKind::Persistent => b + lines[b..].iter().position(|l| has(l, kind.end_needle()))?,
    };
    let (b, e) = if b <= e { (b, e) } else { (e, b) };
    Some(Region {
        range: lines[b].start..lines[e].end,
        body: lines[b].end..lines[e].start.max(lines[b].end),
    })
}

/// Contenu d'une région (entre les marqueurs).
///
/// ```
/// use glfos_nix::regions::{body, render, RegionKind};
/// let src = format!("{{\n{}}}\n", render(RegionKind::Persistent, "  x = 1;\n"));
/// assert_eq!(body(&src, RegionKind::Persistent), Some("  x = 1;\n"));
/// ```
pub fn body(content: &str, kind: RegionKind) -> Option<&str> {
    find(content, kind).map(|r| &content[r.body])
}

/// Région complète : marqueurs et contenu, terminée par une fin de ligne.
///
/// ```
/// use glfos_nix::regions::{render, RegionKind};
/// assert_eq!(
///     render(RegionKind::Managed, "  a = 1;"),
///     "  # >>> glf-customizer managed >>>\n  a = 1;\n  # <<< glf-customizer managed <<<\n"
/// );
/// ```
pub fn render(kind: RegionKind, body: &str) -> String {
    let mut out = String::with_capacity(body.len() + 80);
    out.push_str(kind.begin_line());
    out.push('\n');
    out.push_str(body);
    if !body.is_empty() && !body.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(kind.end_line());
    out.push('\n');
    out
}

/// Remplace la région `kind` par `region` (marqueurs compris, voir
/// [`render`]). `None` si la région n'existe pas : le panneau recrée alors le
/// fichier depuis son modèle.
///
/// ```
/// use glfos_nix::regions::{render, replace, RegionKind};
///
/// let src = "# avant\n{\n  # >>> glf-customizer managed >>>\n  old = 1;\n  # <<< glf-customizer managed <<<\n  mine = 2;\n}\n";
/// let out = replace(src, RegionKind::Managed, &render(RegionKind::Managed, "  new = 1;\n")).unwrap();
/// assert_eq!(out, "# avant\n{\n  # >>> glf-customizer managed >>>\n  new = 1;\n  # <<< glf-customizer managed <<<\n  mine = 2;\n}\n");
/// ```
pub fn replace(content: &str, kind: RegionKind, region: &str) -> Option<String> {
    let r = find(content, kind)?;
    let mut out = String::with_capacity(content.len() + region.len());
    out.push_str(&content[..r.range.start]);
    out.push_str(region);
    out.push_str(&content[r.range.end..]);
    Some(out)
}

/// Retire la région `kind` si elle existe, puis place `region` (s'il y en a
/// une) juste après la région `anchor`, ou en fin de fichier si `anchor`
/// n'existe pas (`place_persistent` de glf-customizer). Sans ancienne région
/// ni nouvelle, le contenu est rendu inchangé.
///
/// ```
/// use glfos_nix::regions::{place_after, render, RegionKind};
///
/// let src = "{\n  # >>> glf-customizer managed >>>\n  # <<< glf-customizer managed <<<\n}\n";
/// let p = render(RegionKind::Persistent, "  networking.hostName = \"glf-host\";\n");
/// let out = place_after(src, RegionKind::Persistent, Some(&p), RegionKind::Managed);
/// assert_eq!(out, format!("{{\n  # >>> glf-customizer managed >>>\n  # <<< glf-customizer managed <<<\n{p}}}\n"));
/// assert_eq!(place_after(&out, RegionKind::Persistent, None, RegionKind::Managed), src);
/// ```
pub fn place_after(
    content: &str,
    kind: RegionKind,
    region: Option<&str>,
    anchor: RegionKind,
) -> String {
    let old = find(content, kind);
    if old.is_none() && region.is_none() {
        return content.to_owned();
    }
    let kept = match &old {
        Some(r) => format!("{}{}", &content[..r.range.start], &content[r.range.end..]),
        None => content.to_owned(),
    };
    let Some(region) = region else {
        return kept;
    };
    // Après la ligne de fermeture de l'ancre (première ligne qui contient
    // son repère de fin), sinon en fin de fichier.
    let at = lines(&kept)
        .into_iter()
        .find(|l| kept[l.clone()].contains(anchor.end_needle()))
        .map_or(kept.len(), |l| l.end);
    let mut out = String::with_capacity(kept.len() + region.len() + 1);
    out.push_str(&kept[..at]);
    if at > 0 && !kept[..at].ends_with('\n') {
        out.push('\n');
    }
    out.push_str(region);
    out.push_str(&kept[at..]);
    out
}

/// Lignes situées hors de toute région balisée (pour repérer ce que
/// l'utilisateur a écrit lui-même, par exemple un `imports` concurrent).
///
/// ```
/// use glfos_nix::regions::lines_outside;
/// let src = "{\n  # >>> glf-customizer managed >>>\n  a = 1;\n  # <<< glf-customizer managed <<<\n  imports = [ ];\n}\n";
/// assert_eq!(lines_outside(src), ["{", "  imports = [ ];", "}"]);
/// ```
pub fn lines_outside(content: &str) -> Vec<&str> {
    let kinds = [RegionKind::Managed, RegionKind::Persistent];
    let mut inside = false;
    let mut out = Vec::new();
    for line in content.lines() {
        if kinds.iter().any(|k| line.contains(k.begin_needle())) {
            inside = true;
        } else if kinds.iter().any(|k| line.contains(k.end_needle())) {
            inside = false;
        } else if !inside {
            out.push(line);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY: &str = "{ lib, options, ... }:\n\n{\n  # >>> glf-customizer managed >>>\n  config = lib.mkMerge [\n  ];\n  # <<< glf-customizer managed <<<\n  # >>> glf-customizer persistent >>>\n  networking.hostName = \"glf-host\";\n  # <<< glf-customizer persistent <<<\n}\n";

    #[test]
    fn markers_are_exactly_those_of_glf_customizer() {
        assert_eq!(
            RegionKind::Managed.begin_line(),
            "  # >>> glf-customizer managed >>>"
        );
        assert_eq!(
            RegionKind::Managed.end_line(),
            "  # <<< glf-customizer managed <<<"
        );
        assert_eq!(
            RegionKind::Persistent.begin_line(),
            "  # >>> glf-customizer persistent >>>"
        );
        assert_eq!(
            RegionKind::Persistent.end_line(),
            "  # <<< glf-customizer persistent <<<"
        );
        assert!(!RegionKind::Persistent
            .begin_line()
            .contains("glf-customizer managed"));
    }

    #[test]
    fn replacing_with_the_same_region_is_identity() {
        let body = body(LEGACY, RegionKind::Managed).unwrap_or_default();
        let region = render(RegionKind::Managed, body);
        assert_eq!(
            replace(LEGACY, RegionKind::Managed, &region).as_deref(),
            Some(LEGACY)
        );
    }

    #[test]
    fn persistent_region_moves_after_the_managed_one() {
        let src = "{\n  # >>> glf-customizer persistent >>>\n  x = 1;\n  # <<< glf-customizer persistent <<<\n  # >>> glf-customizer managed >>>\n  # <<< glf-customizer managed <<<\n}\n";
        let p = render(RegionKind::Persistent, "  x = 2;\n");
        let out = place_after(src, RegionKind::Persistent, Some(&p), RegionKind::Managed);
        assert_eq!(out, format!("{{\n  # >>> glf-customizer managed >>>\n  # <<< glf-customizer managed <<<\n{p}}}\n"));
    }

    #[test]
    fn crlf_and_missing_final_newline_are_kept() {
        let src =
            "a\r\n  # >>> glf-customizer managed >>>\r\n  # <<< glf-customizer managed <<<\r\nz";
        let out =
            replace(src, RegionKind::Managed, &render(RegionKind::Managed, "")).unwrap_or_default();
        assert!(out.starts_with("a\r\n  # >>>"));
        assert!(out.ends_with("<<<\nz"));
    }

    #[test]
    fn region_without_end_is_not_found() {
        assert!(find("  # >>> glf-customizer managed >>>\n", RegionKind::Managed).is_none());
        assert!(find(
            "  # >>> glf-customizer persistent >>>\n",
            RegionKind::Persistent
        )
        .is_none());
    }
}
