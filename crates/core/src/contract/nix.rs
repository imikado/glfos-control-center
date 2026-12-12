use std::path::Path;

use super::PortError;

/// Évaluation Nix (spec §4.5, §5.8) : `nix-instantiate --parse`, `nix eval
/// --json`, pré-évaluation de `toplevel.drvPath`. Implémenté par
/// `glfos-system` (programmes appelés par chemin absolu du store, §8.1).
pub trait NixEvaluator: Send + Sync {
    /// Vérifie la syntaxe d'un fichier Nix (`nix-instantiate --parse`).
    /// L'erreur [`PortError::Parse`] porte le message de Nix.
    fn parse_check(&self, source: &str) -> Result<(), PortError>;

    /// Évalue une expression et renvoie son résultat JSON (`nix eval --json
    /// --expr`), avec les vrais `lib` et `pkgs` du système si l'expression les
    /// importe (migration, §4.5).
    fn eval_json(&self, expression: &str) -> Result<serde_json::Value, PortError>;

    /// Pré-évaluation : `drvPath` de
    /// `nixosConfigurations."<configuration>".config.system.build.toplevel`
    /// du flake situé dans `flake_dir` (copie temporaire de `/etc/nixos`, §5.1
    /// étape 8, §5.8).
    fn toplevel_drv_path(&self, flake_dir: &Path, configuration: &str)
        -> Result<String, PortError>;
}

/// Mise en forme du Nix généré (`nixfmt`, facultatif, §4.5, §8.7).
pub trait NixFormatter: Send + Sync {
    /// Vrai si `nixfmt` est disponible.
    fn is_available(&self) -> bool;

    /// Met en forme ; [`PortError::Unavailable`] si `nixfmt` est absent (le
    /// générateur garde alors sa propre indentation).
    fn format(&self, source: &str) -> Result<String, PortError>;
}
