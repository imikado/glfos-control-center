//! Bac à sable sur disque : une racine temporaire `GLFOS_CC_ROOT` (spec §8.3).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use glfos_core::entity::ENV_ROOT;
use glfos_core::SystemPaths;

use crate::tree::NixosTree;

/// Racine de test temporaire, effacée à la fin du test : `/etc/nixos`,
/// `/var/lib`, `/run`… sont déplacés dessous. Pour les tests qui passent par
/// les vrais adaptateurs (`glfos-system`) ou par un binaire lancé avec
/// `GLFOS_CC_ROOT` (helper compilé avec la feature `testing`, faux
/// `glf-update`…).
///
/// ```
/// use glfos_panel_testkit::{NixosTree, Sandbox};
///
/// let sandbox = Sandbox::with_tree(&NixosTree::fresh_install()).unwrap();
/// assert!(sandbox.paths().etc_nixos.join("flake.nix").is_file());
/// let env = sandbox.env();
/// assert_eq!(env[0].0, "GLFOS_CC_ROOT");
/// ```
#[derive(Debug)]
pub struct Sandbox {
    dir: tempfile::TempDir,
    paths: SystemPaths,
}

impl Sandbox {
    /// Racine vide (avec `etc/nixos`, `var/lib`, `run`).
    pub fn new() -> std::io::Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("glfos-cc-test-")
            .tempdir()?;
        let paths = SystemPaths::under_root(dir.path());
        for d in [
            &paths.etc_nixos,
            &paths.root.join("var/lib"),
            &paths.root.join("run"),
        ] {
            std::fs::create_dir_all(d)?;
        }
        Ok(Sandbox { dir, paths })
    }

    /// Racine qui contient `tree`.
    pub fn with_tree(tree: &NixosTree) -> std::io::Result<Self> {
        let sandbox = Sandbox::new()?;
        tree.write_to(&sandbox.paths)?;
        Ok(sandbox)
    }

    /// Dossier racine.
    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    /// Chemins système déplacés sous la racine.
    pub fn paths(&self) -> &SystemPaths {
        &self.paths
    }

    /// Variables d'environnement à passer à un processus lancé dans le bac à
    /// sable (`GLFOS_CC_ROOT`).
    pub fn env(&self) -> Vec<(&'static str, OsString)> {
        vec![(ENV_ROOT, self.dir.path().as_os_str().to_owned())]
    }

    /// Chemin réel d'un fichier de `/etc/nixos`.
    pub fn nixos(&self, rel: &str) -> PathBuf {
        self.paths.etc_nixos.join(rel)
    }

    /// Contenu texte d'un fichier de `/etc/nixos` (`None` s'il est absent).
    pub fn read_nixos(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.nixos(rel)).ok()
    }

    /// Arborescence `/etc/nixos` actuelle (fichiers ordinaires).
    pub fn capture(&self) -> std::io::Result<NixosTree> {
        let mut tree = NixosTree::empty();
        let mut stack = vec![self.paths.etc_nixos.clone()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir)? {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    stack.push(entry.path());
                } else if kind.is_file() {
                    let path = entry.path();
                    let rel = path
                        .strip_prefix(&self.paths.etc_nixos)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    tree = tree.with_file(&rel, std::fs::read(&path)?);
                }
            }
        }
        Ok(tree)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_round_trip() {
        let tree = NixosTree::fresh_install().with_file("customConfig/GLF-Apps/x/a.nix", "{ }");
        let sandbox = Sandbox::with_tree(&tree).unwrap();
        assert!(sandbox.paths().is_sandboxed());
        assert!(sandbox.root().join("var/lib").is_dir());
        assert_eq!(
            sandbox
                .read_nixos("customConfig/GLF-Apps/x/a.nix")
                .as_deref(),
            Some("{ }")
        );
        assert_eq!(sandbox.capture().unwrap(), tree);
        let from_env = SystemPaths::from_env(|name| {
            sandbox
                .env()
                .into_iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v)
        });
        assert_eq!(&from_env, sandbox.paths());
        let root = sandbox.root().to_path_buf();
        drop(sandbox);
        assert!(!root.exists());
    }
}
