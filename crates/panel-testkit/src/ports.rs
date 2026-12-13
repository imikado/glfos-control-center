//! Assemblage des doublures en un [`Ports`] ([`TestPorts`]).

use std::path::PathBuf;
use std::sync::Arc;

use glfos_core::contract::{Ports, RunMode};
use glfos_core::SystemPaths;

use crate::doubles::{
    FakeClock, FakeDesktop, FakeExecutor, FakeFormatter, FakeUpdateMonitor, FakeUsers, MemFs,
    ScriptedNix,
};
use crate::tree::NixosTree;

/// Racine fictive des chemins de [`TestPorts`] : aucun fichier réel n'est
/// touché (tout passe par [`MemFs`]).
pub const MEM_ROOT: &str = "/glfos-cc-test-root";

/// Toutes les doublures, gardées pour les assertions, et le [`Ports`] qui
/// les regroupe ([`TestPorts::ports`]).
///
/// ```
/// use glfos_panel_testkit::{NixosTree, TestPorts};
///
/// let t = TestPorts::with_tree(&NixosTree::fresh_install());
/// let ports = t.ports();
/// let flake = ports.fs.read(&t.nixos("flake.nix")).unwrap();
/// assert!(flake.is_some());
/// assert_eq!(t.fs.paths_read(), [t.nixos("flake.nix")]);
/// ```
#[derive(Debug, Clone)]
pub struct TestPorts {
    /// Mode d'exécution (défaut `System`).
    pub mode: RunMode,
    /// Chemins (sous [`MEM_ROOT`]).
    pub paths: SystemPaths,
    /// Fichiers.
    pub fs: Arc<MemFs>,
    /// Évaluateur Nix.
    pub nix: Arc<ScriptedNix>,
    /// `nixfmt` (absent par défaut).
    pub formatter: Arc<FakeFormatter>,
    /// Helper.
    pub executor: Arc<FakeExecutor>,
    /// Utilisateurs.
    pub users: Arc<FakeUsers>,
    /// Bureau.
    pub desktop: Arc<FakeDesktop>,
    /// Horloge.
    pub clock: Arc<FakeClock>,
    /// glf-update.
    pub updates: Arc<FakeUpdateMonitor>,
}

impl Default for TestPorts {
    fn default() -> Self {
        TestPorts::with_fs(MemFs::new())
    }
}

impl TestPorts {
    /// Doublures par défaut, système de fichiers vide.
    pub fn new() -> Self {
        TestPorts::default()
    }

    /// Doublures par défaut, avec ce système de fichiers.
    pub fn with_fs(fs: MemFs) -> Self {
        TestPorts {
            mode: RunMode::System,
            paths: SystemPaths::under_root(MEM_ROOT),
            fs: Arc::new(fs),
            nix: Arc::new(ScriptedNix::new()),
            formatter: Arc::new(FakeFormatter::absent()),
            executor: Arc::new(FakeExecutor::succeeding()),
            users: Arc::new(FakeUsers::default()),
            desktop: Arc::new(FakeDesktop::default()),
            clock: Arc::new(FakeClock::new()),
            updates: Arc::new(FakeUpdateMonitor::default()),
        }
    }

    /// Doublures par défaut, avec `tree` posée dans un [`MemFs`].
    pub fn with_tree(tree: &NixosTree) -> Self {
        let paths = SystemPaths::under_root(MEM_ROOT);
        TestPorts::with_fs(tree.to_memfs(&paths))
    }

    /// Mode `--demo`.
    pub fn demo_mode(mut self) -> Self {
        self.mode = RunMode::Demo;
        self
    }

    /// Le [`Ports`] à passer à `backend(&ports)`.
    pub fn ports(&self) -> Ports {
        Ports {
            mode: self.mode,
            paths: self.paths.clone(),
            fs: self.fs.clone(),
            nix: self.nix.clone(),
            formatter: self.formatter.clone(),
            executor: self.executor.clone(),
            users: self.users.clone(),
            desktop: self.desktop.clone(),
            clock: self.clock.clone(),
            updates: self.updates.clone(),
            dry_run: false,
            demo_scenario: String::new(),
        }
    }

    /// Chemin réel d'un fichier de `/etc/nixos`.
    pub fn nixos(&self, rel: &str) -> PathBuf {
        self.paths.etc_nixos.join(rel)
    }

    /// Arborescence `/etc/nixos` actuelle du [`MemFs`].
    pub fn tree(&self) -> NixosTree {
        NixosTree::capture(&self.fs, &self.paths)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn ports_share_the_doubles() {
        let t = TestPorts::new().demo_mode();
        let ports = t.ports();
        assert_eq!(ports.mode, RunMode::Demo);
        assert!(ports.paths.is_sandboxed());
        assert_eq!(ports.users.current_user().unwrap().name, "glfuser");
        assert!(!ports.formatter.is_available());
        assert!(!ports.updates.lock_held().unwrap());
        let _ = ports.fs.read(Path::new("/x"));
        assert_eq!(t.fs.calls().len(), 1);
        assert_eq!(t.updates.calls().len(), 1);
        assert_eq!(
            t.nixos("flake.nix"),
            Path::new("/glfos-cc-test-root/etc/nixos/flake.nix")
        );
        assert_eq!(t.tree(), NixosTree::empty());
    }
}
