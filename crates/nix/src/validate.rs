//! Validation des fichiers Nix avant application (spec §4.5,
//! « Validation »).
//!
//! Deux niveaux :
//! 1. [`check_syntax`] : analyse par `rnix`, pure et instantanée (utilisable
//!    dans l'interface) ;
//! 2. [`validate`] : la même analyse puis `nix-instantiate --parse` via le
//!    port [`NixEvaluator`] de `glfos-core`, qui fait foi. Cette crate ne lance
//!    aucun processus elle-même : l'adaptateur (`glfos-system`) appelle
//!    `nix-instantiate` par son chemin absolu dans le store (§8.1).

use glfos_core::contract::NixEvaluator;
use glfos_core::PortError;

use crate::syntax::{NixDocument, SyntaxError};

/// Fichier refusé.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    /// Erreur de syntaxe trouvée par `rnix`.
    #[error(transparent)]
    Syntax(#[from] SyntaxError),
    /// Refusé par `nix-instantiate --parse`, ou évaluateur indisponible.
    #[error("nix-instantiate --parse: {0}")]
    Evaluator(#[from] PortError),
}

/// Vérifie la syntaxe avec `rnix` seul.
///
/// ```
/// use glfos_nix::validate::check_syntax;
/// assert!(check_syntax("{ a = 1; }").is_ok());
/// let err = check_syntax("{\n  a = 1\n}").unwrap_err();
/// assert_eq!(err.line, 3);
/// ```
pub fn check_syntax(source: &str) -> Result<(), SyntaxError> {
    NixDocument::parse(source).map(|_| ())
}

/// Vérifie la syntaxe avec `rnix`, puis avec `nix-instantiate --parse`
/// (port [`NixEvaluator`]). L'évaluateur n'est pas appelé si `rnix` refuse
/// déjà le fichier.
///
/// ```
/// use glfos_core::contract::NixEvaluator;
/// use glfos_core::PortError;
/// use glfos_nix::validate::{validate, ValidationError};
///
/// struct Accepts;
/// impl NixEvaluator for Accepts {
///     fn parse_check(&self, _: &str) -> Result<(), PortError> { Ok(()) }
///     fn eval_json(&self, _: &str) -> Result<serde_json::Value, PortError> {
///         Err(PortError::NotImplemented("eval_json"))
///     }
///     fn toplevel_drv_path(&self, _: &std::path::Path, _: &str) -> Result<String, PortError> {
///         Err(PortError::NotImplemented("toplevel_drv_path"))
///     }
/// }
/// assert!(validate("{ }", &Accepts).is_ok());
/// assert!(matches!(validate("{", &Accepts), Err(ValidationError::Syntax(_))));
/// ```
pub fn validate(source: &str, evaluator: &dyn NixEvaluator) -> Result<(), ValidationError> {
    check_syntax(source)?;
    evaluator.parse_check(source)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Counting(AtomicUsize);

    impl NixEvaluator for Counting {
        fn parse_check(&self, _: &str) -> Result<(), PortError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(PortError::Unavailable("nix-instantiate".into()))
        }
        fn eval_json(&self, _: &str) -> Result<serde_json::Value, PortError> {
            Err(PortError::NotImplemented("eval_json"))
        }
        fn toplevel_drv_path(&self, _: &std::path::Path, _: &str) -> Result<String, PortError> {
            Err(PortError::NotImplemented("toplevel_drv_path"))
        }
    }

    #[test]
    fn evaluator_is_only_called_on_valid_syntax() {
        let ev = Counting(AtomicUsize::new(0));
        assert!(matches!(
            validate("{ a = ; }", &ev),
            Err(ValidationError::Syntax(_))
        ));
        assert_eq!(ev.0.load(Ordering::SeqCst), 0);
        assert!(matches!(
            validate("{ }", &ev),
            Err(ValidationError::Evaluator(PortError::Unavailable(_)))
        ));
        assert_eq!(ev.0.load(Ordering::SeqCst), 1);
    }
}
