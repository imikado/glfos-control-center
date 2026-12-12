//! Diff ligne à ligne des fichiers générés, pour le résumé « Voir » (spec §3.3).
//!
//! Plus longue sous-séquence commune (O(n·m)) : les fichiers générés sont
//! courts. Au-delà de [`MAX_CELLS`], le diff se replie sur « tout retiré,
//! tout ajouté » plutôt que de consommer trop de mémoire.

/// Une ligne du diff. Le préfixe textuel (`+`, `-`, ` `) porte l'information :
/// l'affichage ne dépend jamais de la seule couleur (§7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    /// Ligne inchangée.
    Same(String),
    /// Ligne ajoutée.
    Added(String),
    /// Ligne retirée.
    Removed(String),
}

impl DiffLine {
    /// Ligne au format unifié (`+texte`, `-texte`, ` texte`).
    pub fn to_unified(&self) -> String {
        match self {
            DiffLine::Same(l) => format!(" {l}"),
            DiffLine::Added(l) => format!("+{l}"),
            DiffLine::Removed(l) => format!("-{l}"),
        }
    }
}

/// Taille maximale de la table de programmation dynamique.
pub const MAX_CELLS: usize = 4_000_000;

/// Diff de `old` (absent : fichier créé) vers `new`.
pub fn diff_lines(old: Option<&str>, new: &str) -> Vec<DiffLine> {
    let a: Vec<&str> = old.map(|o| o.lines().collect()).unwrap_or_default();
    let b: Vec<&str> = new.lines().collect();
    let (n, m) = (a.len(), b.len());
    if n.saturating_mul(m) > MAX_CELLS {
        return a
            .iter()
            .map(|l| DiffLine::Removed((*l).to_owned()))
            .chain(b.iter().map(|l| DiffLine::Added((*l).to_owned())))
            .collect();
    }
    // lcs[i][j] = longueur de la PLSC de a[i..] et b[j..].
    let mut lcs = vec![0u32; (n + 1) * (m + 1)];
    let idx = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[idx(i, j)] = if a[i] == b[j] {
                lcs[idx(i + 1, j + 1)] + 1
            } else {
                lcs[idx(i + 1, j)].max(lcs[idx(i, j + 1)])
            };
        }
    }
    let mut out = Vec::with_capacity(n.max(m));
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(DiffLine::Same(a[i].to_owned()));
            i += 1;
            j += 1;
        } else if lcs[idx(i + 1, j)] >= lcs[idx(i, j + 1)] {
            out.push(DiffLine::Removed(a[i].to_owned()));
            i += 1;
        } else {
            out.push(DiffLine::Added(b[j].to_owned()));
            j += 1;
        }
    }
    out.extend(a[i..].iter().map(|l| DiffLine::Removed((*l).to_owned())));
    out.extend(b[j..].iter().map(|l| DiffLine::Added((*l).to_owned())));
    out
}

/// Nombre de lignes ajoutées et retirées.
pub fn stats(diff: &[DiffLine]) -> (usize, usize) {
    diff.iter().fold((0, 0), |(add, rem), line| match line {
        DiffLine::Added(_) => (add + 1, rem),
        DiffLine::Removed(_) => (add, rem + 1),
        DiffLine::Same(_) => (add, rem),
    })
}

/// Diff au format unifié, en ne gardant que `context` lignes inchangées
/// autour de chaque modification (`…` pour les lignes omises).
pub fn render_unified(diff: &[DiffLine], context: usize) -> String {
    let changed: Vec<bool> = diff
        .iter()
        .map(|l| !matches!(l, DiffLine::Same(_)))
        .collect();
    let keep = |i: usize| {
        let lo = i.saturating_sub(context);
        let hi = (i + context + 1).min(diff.len());
        changed[lo..hi].iter().any(|c| *c)
    };
    let mut out = String::new();
    let mut skipped = false;
    for (i, line) in diff.iter().enumerate() {
        if keep(i) {
            if skipped {
                out.push_str("…\n");
                skipped = false;
            }
            out.push_str(&line.to_unified());
            out.push('\n');
        } else {
            skipped = true;
        }
    }
    if skipped && !out.is_empty() {
        out.push_str("…\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_file_is_all_added() {
        let d = diff_lines(None, "a\nb\n");
        assert_eq!(
            d,
            vec![DiffLine::Added("a".into()), DiffLine::Added("b".into())]
        );
        assert_eq!(stats(&d), (2, 0));
    }

    #[test]
    fn modification_in_the_middle() {
        let d = diff_lines(Some("a\nb\nc\n"), "a\nB\nc\n");
        assert_eq!(
            d,
            vec![
                DiffLine::Same("a".into()),
                DiffLine::Removed("b".into()),
                DiffLine::Added("B".into()),
                DiffLine::Same("c".into()),
            ]
        );
        assert_eq!(render_unified(&d, 0), "…\n-b\n+B\n…\n");
        assert_eq!(render_unified(&d, 1), " a\n-b\n+B\n c\n");
    }

    #[test]
    fn identical_files_render_nothing() {
        let d = diff_lines(Some("x\ny"), "x\ny");
        assert_eq!(stats(&d), (0, 0));
        assert_eq!(render_unified(&d, 3), "");
    }

    #[test]
    fn huge_files_fall_back() {
        let old = "a\n".repeat(3000);
        let new = "b\n".repeat(3000);
        let d = diff_lines(Some(&old), &new);
        assert_eq!(stats(&d), (3000, 3000));
    }
}
