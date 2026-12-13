//! Accès au corpus de tests (`tests/corpus/`, TEST-00) et aux résultats de
//! caractérisation des anciennes applications (`tests/corpus/expected/legacy/`).
//!
//! Le corpus est lu **à l'exécution** depuis le dépôt (ou depuis
//! `GLFOS_CC_CORPUS`, s'il est défini) : un fichier ajouté par TEST-00 est
//! utilisable sans recompiler le testkit.

use std::path::{Path, PathBuf};

/// Variable d'environnement : dossier du corpus, à la place de
/// `<dépôt>/tests/corpus`.
pub const ENV_CORPUS: &str = "GLFOS_CC_CORPUS";

/// Erreur d'accès au corpus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CorpusError {
    /// Le dossier du corpus n'existe pas (branche sans `corpus-v1`).
    Missing(PathBuf),
    /// Fichier absent ou illisible.
    Read {
        /// Fichier.
        path: PathBuf,
        /// Message.
        message: String,
    },
    /// Résultat attendu qui n'est pas du JSON valide, ou champ absent.
    Format {
        /// Fichier.
        path: PathBuf,
        /// Message.
        message: String,
    },
}

impl std::fmt::Display for CorpusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CorpusError::Missing(dir) => write!(
                f,
                "test corpus not found at {} (merged with tag corpus-v1; set {ENV_CORPUS} to override)",
                dir.display()
            ),
            CorpusError::Read { path, message } => {
                write!(f, "cannot read {}: {message}", path.display())
            }
            CorpusError::Format { path, message } => {
                write!(f, "unexpected content in {}: {message}", path.display())
            }
        }
    }
}

impl std::error::Error for CorpusError {}

/// Dossier du corpus : `GLFOS_CC_CORPUS`, sinon `<dépôt>/tests/corpus`.
pub fn dir() -> PathBuf {
    match std::env::var_os(ENV_CORPUS) {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus"),
    }
}

/// Vrai si le corpus est présent.
pub fn available() -> bool {
    dir().join("README.md").is_file()
}

/// Chemin d'un fichier du corpus (`firewall/disabled.nix`…).
pub fn path(rel: &str) -> Result<PathBuf, CorpusError> {
    let dir = dir();
    if !dir.is_dir() {
        return Err(CorpusError::Missing(dir));
    }
    Ok(dir.join(rel))
}

/// Contenu d'un fichier du corpus, en octets.
pub fn read_bytes(rel: &str) -> Result<Vec<u8>, CorpusError> {
    let path = path(rel)?;
    std::fs::read(&path).map_err(|e| CorpusError::Read {
        path,
        message: e.to_string(),
    })
}

/// Contenu d'un fichier texte du corpus.
pub fn read(rel: &str) -> Result<String, CorpusError> {
    let path = path(rel)?;
    std::fs::read_to_string(&path).map_err(|e| CorpusError::Read {
        path,
        message: e.to_string(),
    })
}

/// Fichiers d'un dossier du corpus (noms relatifs au corpus, triés).
pub fn list(subdir: &str) -> Result<Vec<String>, CorpusError> {
    let path = path(subdir)?;
    let entries = std::fs::read_dir(&path).map_err(|e| CorpusError::Read {
        path: path.clone(),
        message: e.to_string(),
    })?;
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| CorpusError::Read {
            path: path.clone(),
            message: e.to_string(),
        })?;
        if entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            out.push(format!(
                "{}/{}",
                subdir.trim_end_matches('/'),
                entry.file_name().to_string_lossy()
            ));
        }
    }
    out.sort();
    Ok(out)
}

/// Résultat attendu d'une ancienne application, produit par
/// `tools/legacy-harness/run.sh` : `expected/legacy/<application>/<rel>`
/// (ex. `legacy_expected("nix-firewall-mngt", "generate/custom-mixed.json")`).
pub fn legacy_expected(app: &str, rel: &str) -> Result<serde_json::Value, CorpusError> {
    let rel = format!("expected/legacy/{app}/{rel}");
    let text = read(&rel)?;
    serde_json::from_str(&text).map_err(|e| CorpusError::Format {
        path: dir().join(&rel),
        message: e.to_string(),
    })
}

/// Champ texte d'un résultat attendu (`generated_nix`, `written`…), désigné
/// par un pointeur JSON (`/generated_nix`, `/files/0/content`).
pub fn legacy_text(app: &str, rel: &str, pointer: &str) -> Result<String, CorpusError> {
    let value = legacy_expected(app, rel)?;
    value
        .pointer(pointer)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| CorpusError::Format {
            path: dir().join(format!("expected/legacy/{app}/{rel}")),
            message: format!("no string at {pointer}"),
        })
}

/// Pour un test qui a besoin du corpus : `Some(())` s'il est présent ;
/// sinon, un message sur la sortie d'erreur et `None` (le test s'arrête sans
/// échouer tant que `corpus-v1` n'est pas dans la branche).
///
/// ```
/// if glfos_panel_testkit::corpus::require("mon test").is_none() {
///     return;
/// }
/// ```
pub fn require(test: &str) -> Option<()> {
    if available() {
        Some(())
    } else {
        eprintln!("{test}: skipped, {}", CorpusError::Missing(dir()));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_corpus_is_reported() {
        let err = CorpusError::Missing(PathBuf::from("/nowhere"));
        assert!(err.to_string().contains("corpus-v1"));
    }

    #[test]
    fn reads_the_corpus_when_present() {
        if require("reads_the_corpus_when_present").is_none() {
            return;
        }
        assert!(read("README.md").unwrap().contains("Corpus"));
        let firewall = list("firewall").unwrap();
        assert!(firewall.iter().all(|f| f.starts_with("firewall/")));
        assert!(!firewall.is_empty());
        let nix = legacy_text(
            "nix-firewall-mngt",
            "generate/custom-mixed.json",
            "/generated_nix",
        )
        .unwrap();
        assert!(nix.contains("networking.firewall"));
        assert!(read("nope/nope.nix").is_err());
    }
}
