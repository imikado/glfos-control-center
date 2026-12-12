//! Outils communs : racine du dépôt, écriture prudente de fichiers, édition
//! de texte par sections, noms.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Erreur d'une commande `xtask` : un message destiné à la personne qui la
/// lance, qui dit quoi corriger.
pub type Result<T> = std::result::Result<T, String>;

/// Racine du workspace : premier dossier, depuis `start` en remontant, dont le
/// `Cargo.toml` contient `[workspace]`.
pub fn find_root(start: &Path) -> Result<PathBuf> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        let manifest = d.join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&manifest) {
            if text.lines().any(|l| l.trim() == "[workspace]") {
                return Ok(d.to_path_buf());
            }
        }
        dir = d.parent();
    }
    Err(format!(
        "no Cargo workspace found above {}: run cargo xtask from the repository",
        start.display()
    ))
}

/// Lit un fichier texte, avec un message d'erreur qui nomme le fichier.
pub fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

/// Écrit un fichier texte (dossiers parents compris).
pub fn write(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(path, content).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Chemin relatif à la racine, pour les messages.
pub fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// Ce qu'une commande génératrice va faire d'un fichier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Fichier absent : créé.
    Create,
    /// Fichier déjà identique : rien à faire (idempotence).
    Unchanged,
    /// Fichier existant mis à jour (inscription, squelette provisoire).
    Replace,
    /// Fichier existant et différent : refus, rien n'est écrit.
    Conflict,
}

/// Fichiers à produire, vérifiés tous avant la première écriture : une
/// commande qui refuse ne laisse jamais un panneau à moitié généré.
#[derive(Debug, Default)]
pub struct Plan {
    files: Vec<(PathBuf, String, Action)>,
}

impl Plan {
    /// Ajoute un fichier. `replaceable` : le fichier existant peut être
    /// remplacé (squelette provisoire).
    pub fn add(&mut self, path: PathBuf, content: String, replaceable: bool) {
        let action = match std::fs::read_to_string(&path) {
            Err(_) if !path.exists() => Action::Create,
            Ok(existing) if existing == content => Action::Unchanged,
            _ if replaceable => Action::Replace,
            _ => Action::Conflict,
        };
        self.files.push((path, content, action));
    }

    /// Fichiers en conflit.
    pub fn conflicts(&self) -> Vec<&Path> {
        self.files
            .iter()
            .filter(|(_, _, a)| *a == Action::Conflict)
            .map(|(p, _, _)| p.as_path())
            .collect()
    }

    /// Contenu prévu pour un fichier du plan.
    pub fn content_of(&self, path: &Path) -> Option<&str> {
        self.files
            .iter()
            .find(|(p, _, _)| p == path)
            .map(|(_, c, _)| c.as_str())
    }

    /// Écrit le plan, ou refuse en listant les conflits. Renvoie le compte
    /// rendu (une ligne par fichier créé ou remplacé).
    pub fn apply(self, root: &Path) -> Result<Vec<String>> {
        let conflicts = self.conflicts();
        if !conflicts.is_empty() {
            let mut message =
                String::from("refusing to overwrite existing files (nothing was written):\n");
            for path in conflicts {
                let _ = writeln!(message, "  {}", rel(root, path));
            }
            message.push_str("Move or delete these files, or merge the generated content by hand.");
            return Err(message);
        }
        let mut report = Vec::new();
        for (path, content, action) in self.files {
            match action {
                Action::Create => {
                    write(&path, &content)?;
                    report.push(format!("created  {}", rel(root, &path)));
                }
                Action::Replace => {
                    write(&path, &content)?;
                    report.push(format!("updated  {}", rel(root, &path)));
                }
                Action::Unchanged | Action::Conflict => {}
            }
        }
        Ok(report)
    }
}

/// Bornes `[début, fin)` (en lignes) de la section TOML `[name]` : de la
/// ligne qui suit l'en-tête jusqu'au prochain en-tête.
pub fn toml_section(lines: &[String], name: &str) -> Option<(usize, usize)> {
    let header = format!("[{name}]");
    let start = lines.iter().position(|l| l.trim() == header)? + 1;
    let end = lines[start..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map_or(lines.len(), |i| start + i);
    Some((start, end))
}

/// Index qui suit la dernière ligne significative (ni vide, ni commentaire)
/// de `[start, end)`, ou `start`.
pub fn after_last_item(lines: &[String], start: usize, end: usize) -> usize {
    (start..end)
        .rev()
        .find(|&i| {
            let t = lines[i].trim();
            !t.is_empty() && !t.starts_with('#')
        })
        .map_or(start, |i| i + 1)
}

/// Découpe un texte en lignes (sans les fins de ligne).
pub fn lines_of(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

/// Recolle des lignes, avec une fin de ligne finale.
pub fn join_lines(lines: &[String]) -> String {
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// `[a-z][a-z0-9-]*`, sans tiret final ni double tiret (même règle que
/// `glfos_panel_api::is_valid_panel_id`).
pub fn is_valid_panel_id(id: &str) -> bool {
    matches!(id.chars().next(), Some('a'..='z'))
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.ends_with('-')
        && !id.contains("--")
}

/// Identifiant Rust d'un nom à tirets : `network-shares` → `network_shares`.
pub fn ident(name: &str) -> String {
    name.replace('-', "_")
}

/// `network-shares` / `system_info` → `NetworkShares` / `SystemInfo`.
pub fn camel(name: &str) -> String {
    name.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

/// `network-shares` → `Network Shares` (titre provisoire du descripteur).
pub fn title(name: &str) -> String {
    name.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Remplace les `{{clé}}` d'un modèle. Une clé inconnue reste visible (et le
/// test des modèles échoue).
pub fn render(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_owned();
    for (key, value) in vars {
        out = out.replace(&format!("{{{{{key}}}}}"), value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(ident("network-shares"), "network_shares");
        assert_eq!(camel("network-shares"), "NetworkShares");
        assert_eq!(camel("system_info"), "SystemInfo");
        assert_eq!(title("network-shares"), "Network Shares");
        assert!(is_valid_panel_id("essai"));
        assert!(is_valid_panel_id("network-shares"));
        assert!(!is_valid_panel_id("Essai"));
        assert!(!is_valid_panel_id("a_b"));
        assert!(!is_valid_panel_id("a-"));
    }

    #[test]
    fn render_replaces_keys() {
        assert_eq!(
            render("{{a}}-{{b}}-{{a}}", &[("a", "x"), ("b", "y")]),
            "x-y-x"
        );
    }

    #[test]
    fn toml_sections() {
        let lines = lines_of("[a]\nx = 1\n\n# c\n[b]\ny = 2\n");
        assert_eq!(toml_section(&lines, "a"), Some((1, 4)));
        assert_eq!(after_last_item(&lines, 1, 4), 2);
        assert_eq!(toml_section(&lines, "b"), Some((5, 6)));
        assert_eq!(toml_section(&lines, "c"), None);
    }

    #[test]
    fn plan_refuses_conflicts_and_is_idempotent() {
        let dir = std::env::temp_dir().join(format!("xtask-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("same"), "same\n").unwrap();
        std::fs::write(dir.join("other"), "mine\n").unwrap();

        let mut plan = Plan::default();
        plan.add(dir.join("new"), "new\n".into(), false);
        plan.add(dir.join("same"), "same\n".into(), false);
        plan.add(dir.join("other"), "generated\n".into(), false);
        assert_eq!(plan.conflicts(), vec![dir.join("other").as_path()]);
        let err = plan.apply(&dir).unwrap_err();
        assert!(err.contains("other"), "{err}");
        assert!(!dir.join("new").exists(), "nothing written on conflict");

        let mut plan = Plan::default();
        plan.add(dir.join("new"), "new\n".into(), false);
        plan.add(dir.join("other"), "generated\n".into(), true);
        let report = plan.apply(&dir).unwrap();
        assert_eq!(report.len(), 2);
        let mut again = Plan::default();
        again.add(dir.join("new"), "new\n".into(), false);
        assert!(again.apply(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
