use std::sync::Arc;

use super::{
    Clock, DesktopEnv, FileSystem, NixEvaluator, NixFormatter, PrivilegedExecutor, SystemUsers,
    Unimplemented, UpdateMonitor,
};
use crate::entity::SystemPaths;

/// Mode d'exécution, choisi par la racine de composition (`crates/app`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunMode {
    /// Vrai système (ou bac à sable `GLFOS_CC_ROOT`).
    #[default]
    System,
    /// Mode `--demo` : adaptateurs en mémoire et données factices fournies par
    /// chaque panneau, aucun accès au système (captures, QA).
    Demo,
}

/// Ports partagés, injectés dans chaque backend de panneau par la racine de
/// composition (`backend(ports)` de la crate `core` du panneau, §4.7).
///
/// Les adaptateurs propres à un panneau (`lsblk`, `smbclient`, D-Bus de
/// `scx_loader`…) sont construits par le panneau lui-même, selon
/// [`Ports::mode`], à partir de ces ports.
#[derive(Clone)]
pub struct Ports {
    /// Mode d'exécution.
    pub mode: RunMode,
    /// Chemins système (§8.3).
    pub paths: SystemPaths,
    /// Fichiers.
    pub fs: Arc<dyn FileSystem>,
    /// Évaluation Nix.
    pub nix: Arc<dyn NixEvaluator>,
    /// `nixfmt`.
    pub formatter: Arc<dyn NixFormatter>,
    /// Lancement du helper (actions immédiates des panneaux, §5.6).
    pub executor: Arc<dyn PrivilegedExecutor>,
    /// Utilisateurs et groupes.
    pub users: Arc<dyn SystemUsers>,
    /// Bureau de l'utilisateur.
    pub desktop: Arc<dyn DesktopEnv>,
    /// Horloge.
    pub clock: Arc<dyn Clock>,
    /// glf-update (§5.9).
    pub updates: Arc<dyn UpdateMonitor>,
    /// `--dry-run` global : les actions immédiates des panneaux doivent le
    /// transmettre à `ExecutionOptions::dry_run` (§5.6).
    pub dry_run: bool,
    /// Scénarios du mode `--demo` (`GLFOS_CC_DEMO`, jetons séparés par des
    /// virgules) ; vide hors démo.
    pub demo_scenario: String,
}

impl Ports {
    /// Ports dont chaque méthode renvoie `NotImplemented` (horloge exceptée) :
    /// point de départ des squelettes et des tests, à compléter champ par champ.
    pub fn unimplemented(paths: SystemPaths) -> Self {
        let u = Arc::new(Unimplemented);
        Ports {
            mode: RunMode::System,
            paths,
            fs: u.clone(),
            nix: u.clone(),
            formatter: u.clone(),
            executor: u.clone(),
            users: u.clone(),
            desktop: u.clone(),
            clock: u.clone(),
            updates: u,
            dry_run: false,
            demo_scenario: String::new(),
        }
    }
}

impl std::fmt::Debug for Ports {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ports")
            .field("mode", &self.mode)
            .field("paths", &self.paths)
            .finish_non_exhaustive()
    }
}
