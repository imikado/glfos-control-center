//! Lecture minimale de sources Rust pour `check-architecture` : chemins
//! (`a::b::{c, d}`) avec leur ligne et le module qui les contient, sans les
//! commentaires ni les littéraux. Pas d'analyseur complet : assez pour des
//! règles d'import, sans dépendance de plus.

/// Un chemin rencontré dans le code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathRef {
    /// Segments (`["std", "fs", "read"]`).
    pub segments: Vec<String>,
    /// Ligne (à partir de 1).
    pub line: usize,
    /// Modules en ligne (`mod tests { … }`) qui contiennent le chemin.
    pub inline_modules: Vec<String>,
}

/// Remplace commentaires, chaînes et caractères par des espaces (les fins de
/// ligne sont gardées, pour les numéros de ligne).
pub fn strip(source: &str) -> String {
    let c: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let blank = |out: &mut String, ch: char| out.push(if ch == '\n' { '\n' } else { ' ' });
    let mut i = 0;
    while i < c.len() {
        let at = |k: usize| c.get(k).copied().unwrap_or('\0');
        let prev_ident = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_');
        if c[i] == '/' && at(i + 1) == '/' {
            while i < c.len() && c[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if c[i] == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            while i < c.len() {
                if c[i] == '/' && at(i + 1) == '*' {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if c[i] == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    blank(&mut out, c[i]);
                    i += 1;
                }
            }
        } else if !prev_ident && (c[i] == 'r' || (c[i] == 'b' && at(i + 1) == 'r')) && {
            let mut k = if c[i] == 'b' { i + 2 } else { i + 1 };
            while at(k) == '#' {
                k += 1;
            }
            at(k) == '"'
        } {
            // Chaîne brute r#"…"#.
            let mut k = if c[i] == 'b' { i + 2 } else { i + 1 };
            let mut hashes = 0;
            while at(k) == '#' {
                hashes += 1;
                k += 1;
            }
            for _ in i..=k {
                out.push(' ');
            }
            i = k + 1;
            while i < c.len() {
                if c[i] == '"' && (1..=hashes).all(|h| at(i + h) == '#') {
                    for _ in 0..=hashes {
                        out.push(' ');
                    }
                    i += hashes + 1;
                    break;
                }
                blank(&mut out, c[i]);
                i += 1;
            }
        } else if c[i] == '"' {
            out.push(' ');
            i += 1;
            while i < c.len() {
                if c[i] == '\\' {
                    blank(&mut out, c[i]);
                    i += 1;
                    if i < c.len() {
                        blank(&mut out, c[i]);
                        i += 1;
                    }
                } else if c[i] == '"' {
                    out.push(' ');
                    i += 1;
                    break;
                } else {
                    blank(&mut out, c[i]);
                    i += 1;
                }
            }
        } else if c[i] == '\'' && (at(i + 1) == '\\' || (at(i + 2) == '\'' && at(i + 1) != '\'')) {
            // Caractère ('a', '\n', '\u{…}') ; un lifetime ('a) reste.
            out.push(' ');
            i += 1;
            while i < c.len() && c[i] != '\'' {
                if c[i] == '\\' {
                    out.push(' ');
                    i += 1;
                }
                if i < c.len() {
                    blank(&mut out, c[i]);
                    i += 1;
                }
            }
            if i < c.len() {
                out.push(' ');
                i += 1;
            }
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    PathSep,
    Open,
    Close,
    Comma,
    Other,
}

fn tokenize(code: &str) -> Vec<(Tok, usize)> {
    let c: Vec<char> = code.chars().collect();
    let mut toks = Vec::new();
    let mut line = 1;
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch == '\n' {
            line += 1;
            i += 1;
        } else if ch.is_whitespace() {
            i += 1;
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            let word: String = c[start..i].iter().collect();
            // r#ident
            if word == "r" && c.get(i) == Some(&'#') {
                i += 1;
                continue;
            }
            toks.push((Tok::Ident(word), line));
        } else if ch == ':' && c.get(i + 1) == Some(&':') {
            toks.push((Tok::PathSep, line));
            i += 2;
        } else {
            toks.push((
                match ch {
                    '{' => Tok::Open,
                    '}' => Tok::Close,
                    ',' => Tok::Comma,
                    _ => Tok::Other,
                },
                line,
            ));
            i += 1;
        }
    }
    toks
}

/// Lit un chemin à partir de `i` (un identifiant) ; renvoie les chemins
/// complets (un par élément d'un groupe `{…}`) et l'index suivant.
fn parse_path(toks: &[(Tok, usize)], mut i: usize) -> (Vec<Vec<String>>, usize) {
    let mut prefix = Vec::new();
    if let Some((Tok::Ident(w), _)) = toks.get(i) {
        prefix.push(w.clone());
        i += 1;
    }
    loop {
        match (toks.get(i).map(|t| &t.0), toks.get(i + 1).map(|t| &t.0)) {
            (Some(Tok::PathSep), Some(Tok::Ident(w))) => {
                prefix.push(w.clone());
                i += 2;
            }
            (Some(Tok::PathSep), Some(Tok::Open)) => {
                i += 2;
                let mut out = Vec::new();
                loop {
                    match toks.get(i).map(|t| &t.0) {
                        Some(Tok::Ident(_)) => {
                            let (items, next) = parse_path(toks, i);
                            for item in items {
                                let mut full = prefix.clone();
                                full.extend(item);
                                out.push(full);
                            }
                            i = next;
                        }
                        Some(Tok::Close) => {
                            i += 1;
                            break;
                        }
                        None => break,
                        _ => i += 1,
                    }
                }
                if out.is_empty() {
                    out.push(prefix);
                }
                return (out, i);
            }
            _ => return (vec![prefix], i),
        }
    }
}

/// Chemins du code, avec les modules en ligne qui les contiennent.
pub fn paths(source: &str) -> Vec<PathRef> {
    let toks = tokenize(&strip(source));
    let mut out = Vec::new();
    // (nom, profondeur d'accolades à l'ouverture)
    let mut modules: Vec<(String, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < toks.len() {
        match &toks[i].0 {
            Tok::Open => {
                depth += 1;
                i += 1;
            }
            Tok::Close => {
                depth = depth.saturating_sub(1);
                while modules.last().is_some_and(|(_, d)| *d > depth) {
                    modules.pop();
                }
                i += 1;
            }
            Tok::Ident(w) if w == "mod" => {
                if let (Some((Tok::Ident(name), _)), Some((Tok::Open, _))) =
                    (toks.get(i + 1), toks.get(i + 2))
                {
                    depth += 1;
                    modules.push((name.clone(), depth));
                    i += 3;
                } else {
                    i += 1;
                }
            }
            Tok::Ident(_) => {
                let line = toks[i].1;
                let (found, next) = parse_path(&toks, i);
                for segments in found {
                    if segments.len() > 1 {
                        out.push(PathRef {
                            segments,
                            line,
                            inline_modules: modules.iter().map(|(n, _)| n.clone()).collect(),
                        });
                    }
                }
                // Le groupe `{…}` a été lu : rééquilibrer la profondeur n'est
                // pas utile, parse_path consomme ses propres accolades.
                i = next.max(i + 1);
            }
            _ => i += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segs(source: &str) -> Vec<String> {
        paths(source)
            .iter()
            .map(|p| p.segments.join("::"))
            .collect()
    }

    #[test]
    fn comments_and_literals_are_ignored() {
        let src = "// std::fs::read\n/* std::process /* nested */ */\nlet s = \"std::fs\";\nlet r = r#\"std::net\"#;\nlet c = '\"'; let l: &'a str = x::y;\n";
        assert_eq!(segs(src), vec!["x::y"]);
        let stripped = strip(src);
        assert_eq!(stripped.lines().count(), src.lines().count());
    }

    #[test]
    fn groups_are_expanded() {
        assert_eq!(
            segs("use std::{fs, io::{self, Read}};\nuse crate::rules::domain::Rule;"),
            vec![
                "std::fs",
                "std::io::self",
                "std::io::Read",
                "crate::rules::domain::Rule"
            ]
        );
        let p = paths("fn f() {}\n\nuse a::b;");
        assert_eq!(p[0].line, 3);
    }

    #[test]
    fn inline_modules_are_tracked() {
        let p = paths("mod tests {\n    use super::x::y;\n}\nuse a::b;\n");
        assert_eq!(p[0].inline_modules, vec!["tests"]);
        assert!(p[1].inline_modules.is_empty());
    }
}
