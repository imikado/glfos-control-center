//! Évaluateur Nix scriptable ([`ScriptedNix`]) et `nixfmt` factice
//! ([`FakeFormatter`]).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use glfos_core::contract::{NixEvaluator, NixFormatter, PortError};

use crate::calls::{lock, CallLog};

/// Un appel reçu par [`ScriptedNix`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixCall {
    /// `parse_check(source)`.
    ParseCheck(String),
    /// `eval_json(expression)`.
    EvalJson(String),
    /// `toplevel_drv_path(flake_dir, configuration)`.
    ToplevelDrvPath {
        /// Dossier du flake.
        flake_dir: PathBuf,
        /// Nom de la configuration.
        configuration: String,
    },
}

type ParseFn = Arc<dyn Fn(&str) -> Result<(), PortError> + Send + Sync>;

enum ParseRule {
    /// Analyse syntaxique par `rnix` (`glfos_nix::validate::check_syntax`) :
    /// une vraie erreur de syntaxe est refusée, comme par `nix-instantiate --parse`.
    Rnix,
    /// Tout est accepté.
    AcceptAll,
    /// Règle fournie par le test.
    Custom(ParseFn),
}

struct Script {
    parse: ParseRule,
    /// Réponses de `eval_json`, essayées dans l'ordre : la première dont
    /// l'aiguille apparaît dans l'expression répond.
    eval: Vec<(String, Result<serde_json::Value, PortError>)>,
    toplevel: Result<String, PortError>,
}

/// [`NixEvaluator`] scriptable.
///
/// Par défaut :
/// - `parse_check` analyse la source avec `rnix` (refuse une vraie erreur de syntaxe) ;
/// - `eval_json` renvoie [`PortError::Unavailable`] tant qu'aucune réponse
///   n'est scriptée ([`ScriptedNix::on_eval`]) ;
/// - `toplevel_drv_path` réussit avec un chemin `.drv` factice.
///
/// Chaque appel est enregistré ([`ScriptedNix::calls`]).
pub struct ScriptedNix {
    script: Mutex<Script>,
    calls: CallLog<NixCall>,
}

/// `drvPath` factice renvoyé par défaut.
pub const FAKE_DRV_PATH: &str =
    "/nix/store/00000000000000000000000000000000-nixos-system-glf-host-26.11.drv";

impl Default for ScriptedNix {
    fn default() -> Self {
        ScriptedNix {
            script: Mutex::new(Script {
                parse: ParseRule::Rnix,
                eval: Vec::new(),
                toplevel: Ok(FAKE_DRV_PATH.to_owned()),
            }),
            calls: CallLog::new(),
        }
    }
}

impl std::fmt::Debug for ScriptedNix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptedNix")
            .field("calls", &self.calls)
            .finish_non_exhaustive()
    }
}

impl ScriptedNix {
    /// Évaluateur par défaut (voir le type).
    pub fn new() -> Self {
        ScriptedNix::default()
    }

    /// Évaluateur absent : chaque méthode renvoie [`PortError::Unavailable`].
    pub fn unavailable() -> Self {
        let nix = ScriptedNix::new();
        nix.parse_with(|_| Err(PortError::Unavailable("nix-instantiate".into())))
            .on_toplevel(Err(PortError::Unavailable("nix".into())));
        nix
    }

    /// Journal des appels.
    pub fn calls(&self) -> &CallLog<NixCall> {
        &self.calls
    }

    /// `parse_check` accepte tout.
    pub fn accept_all(&self) -> &Self {
        lock(&self.script).parse = ParseRule::AcceptAll;
        self
    }

    /// `parse_check` décidé par `rule`.
    pub fn parse_with(
        &self,
        rule: impl Fn(&str) -> Result<(), PortError> + Send + Sync + 'static,
    ) -> &Self {
        lock(&self.script).parse = ParseRule::Custom(Arc::new(rule));
        self
    }

    /// `parse_check` refuse toute source qui contient `needle`, avec le
    /// message `message` (comme le ferait `nix-instantiate --parse`).
    pub fn reject_parse_containing(&self, needle: &str, message: &str) -> &Self {
        let needle = needle.to_owned();
        let message = message.to_owned();
        self.parse_with(move |source| {
            if source.contains(&needle) {
                Err(PortError::Parse {
                    what: "nix-instantiate --parse".into(),
                    message: message.clone(),
                })
            } else {
                glfos_nix::validate::check_syntax(source).map_err(|e| PortError::Parse {
                    what: "nix-instantiate --parse".into(),
                    message: e.to_string(),
                })
            }
        })
    }

    /// Réponse de `eval_json` pour toute expression qui contient `needle`
    /// (`""` : toutes). Les réponses sont essayées dans l'ordre d'ajout.
    pub fn on_eval(&self, needle: &str, result: Result<serde_json::Value, PortError>) -> &Self {
        lock(&self.script).eval.push((needle.to_owned(), result));
        self
    }

    /// Réponse de `toplevel_drv_path` (pré-évaluation, §5.8).
    pub fn on_toplevel(&self, result: Result<String, PortError>) -> &Self {
        lock(&self.script).toplevel = result;
        self
    }
}

impl NixEvaluator for ScriptedNix {
    fn parse_check(&self, source: &str) -> Result<(), PortError> {
        self.calls.record(NixCall::ParseCheck(source.to_owned()));
        let rule = match &lock(&self.script).parse {
            ParseRule::Rnix => None,
            ParseRule::AcceptAll => return Ok(()),
            ParseRule::Custom(f) => Some(f.clone()),
        };
        match rule {
            Some(f) => f(source),
            None => glfos_nix::validate::check_syntax(source).map_err(|e| PortError::Parse {
                what: "nix-instantiate --parse".into(),
                message: e.to_string(),
            }),
        }
    }

    fn eval_json(&self, expression: &str) -> Result<serde_json::Value, PortError> {
        self.calls.record(NixCall::EvalJson(expression.to_owned()));
        lock(&self.script)
            .eval
            .iter()
            .find(|(needle, _)| expression.contains(needle.as_str()))
            .map(|(_, result)| result.clone())
            .unwrap_or_else(|| Err(PortError::Unavailable("nix eval (not scripted)".into())))
    }

    fn toplevel_drv_path(
        &self,
        flake_dir: &Path,
        configuration: &str,
    ) -> Result<String, PortError> {
        self.calls.record(NixCall::ToplevelDrvPath {
            flake_dir: flake_dir.to_path_buf(),
            configuration: configuration.to_owned(),
        });
        lock(&self.script).toplevel.clone()
    }
}

type FormatFn = Arc<dyn Fn(&str) -> Result<String, PortError> + Send + Sync>;

/// `nixfmt` factice : absent, identité, ou transformation fournie.
/// Enregistre les sources reçues.
pub struct FakeFormatter {
    format: Option<FormatFn>,
    calls: CallLog<String>,
}

impl std::fmt::Debug for FakeFormatter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeFormatter")
            .field("available", &self.format.is_some())
            .finish_non_exhaustive()
    }
}

impl Default for FakeFormatter {
    /// Absent : le générateur garde sa propre indentation (§4.5).
    fn default() -> Self {
        FakeFormatter::absent()
    }
}

impl FakeFormatter {
    /// `nixfmt` absent.
    pub fn absent() -> Self {
        FakeFormatter {
            format: None,
            calls: CallLog::new(),
        }
    }

    /// `nixfmt` présent, qui rend la source telle quelle.
    pub fn identity() -> Self {
        FakeFormatter::with(|s| Ok(s.to_owned()))
    }

    /// `nixfmt` présent, avec la transformation `f`.
    pub fn with(f: impl Fn(&str) -> Result<String, PortError> + Send + Sync + 'static) -> Self {
        FakeFormatter {
            format: Some(Arc::new(f)),
            calls: CallLog::new(),
        }
    }

    /// Sources reçues.
    pub fn calls(&self) -> &CallLog<String> {
        &self.calls
    }
}

impl NixFormatter for FakeFormatter {
    fn is_available(&self) -> bool {
        self.format.is_some()
    }

    fn format(&self, source: &str) -> Result<String, PortError> {
        self.calls.record(source.to_owned());
        match &self.format {
            Some(f) => f(source),
            None => Err(PortError::Unavailable("nixfmt".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_parse_uses_rnix() {
        let nix = ScriptedNix::new();
        assert!(nix.parse_check("{ a = 1; }").is_ok());
        assert!(matches!(
            nix.parse_check("{ a = 1 }"),
            Err(PortError::Parse { .. })
        ));
        nix.accept_all();
        assert!(nix.parse_check("{ a = 1 }").is_ok());
        assert_eq!(nix.calls().len(), 3);
    }

    #[test]
    fn reject_containing() {
        let nix = ScriptedNix::new();
        nix.reject_parse_containing("evil", "unexpected evil");
        assert!(nix.parse_check("{ evil = 1; }").is_err());
        assert!(nix.parse_check("{ good = 1; }").is_ok());
    }

    #[test]
    fn scripted_eval_and_toplevel() {
        let nix = ScriptedNix::new();
        assert!(matches!(
            nix.eval_json("1 + 1"),
            Err(PortError::Unavailable(_))
        ));
        nix.on_eval("samba", Ok(serde_json::json!({"shares": []})))
            .on_eval("", Ok(serde_json::json!(null)));
        assert_eq!(
            nix.eval_json("import ./samba.nix").unwrap(),
            serde_json::json!({"shares": []})
        );
        assert_eq!(nix.eval_json("x").unwrap(), serde_json::Value::Null);
        assert_eq!(
            nix.toplevel_drv_path(Path::new("/tmp/f"), "GLF-OS")
                .unwrap(),
            FAKE_DRV_PATH
        );
        nix.on_toplevel(Err(PortError::Other("infinite recursion".into())));
        assert!(nix
            .toplevel_drv_path(Path::new("/tmp/f"), "GLF-OS")
            .is_err());
        assert_eq!(nix.calls().all()[2], NixCall::EvalJson("x".into()));
    }

    #[test]
    fn unavailable_evaluator() {
        let nix = ScriptedNix::unavailable();
        assert!(matches!(
            nix.parse_check("{ }"),
            Err(PortError::Unavailable(_))
        ));
        assert!(nix.toplevel_drv_path(Path::new("/f"), "x").is_err());
    }

    #[test]
    fn formatter() {
        assert!(!FakeFormatter::absent().is_available());
        assert!(FakeFormatter::absent().format("{ }").is_err());
        let fmt = FakeFormatter::with(|s| Ok(s.trim().to_owned()));
        assert!(fmt.is_available());
        assert_eq!(fmt.format("  { }  ").unwrap(), "{ }");
        assert_eq!(fmt.calls().all(), ["  { }  "]);
        assert_eq!(FakeFormatter::identity().format("x").unwrap(), "x");
    }
}
