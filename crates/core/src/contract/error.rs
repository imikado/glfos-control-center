use std::path::PathBuf;

/// Erreur d'un port. Les messages ne contiennent jamais de secret (§8.1).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PortError {
    /// Adaptateur pas encore écrit (vague 0 : jamais de `todo!()`).
    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),
    /// Erreur d'entrée/sortie.
    #[error("{path}: {message}")]
    Io {
        /// Fichier concerné.
        path: PathBuf,
        /// Message d'erreur.
        message: String,
    },
    /// Programme externe en échec.
    #[error("{program} failed ({status}): {stderr}")]
    Command {
        /// Programme (chemin absolu).
        program: PathBuf,
        /// Code de sortie ou signal.
        status: String,
        /// Fin de la sortie d'erreur.
        stderr: String,
    },
    /// Délai maximal dépassé (chaque commande externe en a un, §5.8).
    #[error("{0} timed out")]
    Timeout(String),
    /// Service ou programme absent (ex. `nixfmt`, `scx_loader`).
    #[error("unavailable: {0}")]
    Unavailable(String),
    /// Données lues mais non reconnues.
    #[error("cannot parse {what}: {message}")]
    Parse {
        /// Élément concerné.
        what: String,
        /// Message d'erreur.
        message: String,
    },
    /// Autre erreur.
    #[error("{0}")]
    Other(String),
}
