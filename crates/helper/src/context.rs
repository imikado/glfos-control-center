//! Tout ce dont la séquence d'application a besoin, injecté par la racine de
//! composition (`main.rs`) ou par les tests.

use std::path::PathBuf;
use std::time::Duration;

use glfos_core::contract::Ports;
use glfos_core::entity::PlanLimits;
use glfos_core::usecase::{NixEditor, Whitelist};
use glfos_panel_api::{PanelDescriptor, PrivilegedHandler};

use crate::host::Host;

/// Pré-évaluation (§5.1 étape 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreEvaluation {
    /// `nix eval` du `drvPath` de la configuration sur une copie de `/etc/nixos`.
    Run,
    /// Sautée : seulement dans un binaire de test (feature `testing`,
    /// `GLFOS_CC_PREEVAL=skip`), pour ne pas évaluer un vrai flake en bac à sable.
    Skip,
}

/// Réglages de la séquence.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Limites du plan (§5.8).
    pub limits: PlanLimits,
    /// Attente maximale d'un glf-update en cours (§5.9 : 2 h).
    pub wait_limit: Duration,
    /// Intervalle entre deux contrôles du verrou de glf-update.
    pub poll_interval: Duration,
    /// Nombre maximal de relances après un code `75` de glf-update.
    pub max_retries: u32,
    /// `nixos-rebuild` du repli (§5.5), chemin absolu fixé à la compilation.
    pub nixos_rebuild: PathBuf,
    /// Délai des commandes lancées par les actions des panneaux (§5.8).
    pub action_timeout: Duration,
    /// Délai de `glf-update --capabilities`.
    pub capabilities_timeout: Duration,
    /// Sauvegardes gardées (§4.6 : 10 dernières applications).
    pub backups_kept: usize,
    /// Pré-évaluation.
    pub pre_evaluation: PreEvaluation,
    /// Outils Nix de la pré-évaluation. `Some` : elle lance `nix` avec un cache
    /// jetable et privé (`XDG_CACHE_HOME` sous son dossier de travail), pour que
    /// `/root/.cache/nix`, abîmé par une coupure, ne la bloque pas
    /// (BUG-TEST-20-003). `None` : elle passe par `ports.nix` (tests).
    pub nix_tools: Option<glfos_system::command::Tools>,
}

/// `nixos-rebuild` fixé à la compilation par `package.nix`
/// (`GLFOS_CC_NIXOS_REBUILD`, REQ-IMPL-05-001) ; en développement, celui de
/// la génération courante (chemin absolu, jamais `PATH`).
pub const NIXOS_REBUILD: &str = match option_env!("GLFOS_CC_NIXOS_REBUILD") {
    Some(path) => path,
    None => "/run/current-system/sw/bin/nixos-rebuild",
};

impl Default for Settings {
    fn default() -> Self {
        Settings {
            limits: PlanLimits::DEFAULT,
            wait_limit: Duration::from_secs(2 * 60 * 60),
            poll_interval: Duration::from_secs(2),
            max_retries: 20,
            nixos_rebuild: PathBuf::from(NIXOS_REBUILD),
            action_timeout: Duration::from_secs(5 * 60),
            capabilities_timeout: Duration::from_secs(30),
            backups_kept: 10,
            pre_evaluation: PreEvaluation::Run,
            nix_tools: None,
        }
    }
}

/// Contexte d'exécution du helper.
pub struct Context {
    /// Ports partagés : chemins, fichiers (sans lien suivi), Nix, glf-update, horloge.
    pub ports: Ports,
    /// Édition du texte Nix (au-dessus de `glfos-nix`).
    pub editor: Box<dyn NixEditor>,
    /// Opérations système propres au helper.
    pub host: Box<dyn Host>,
    /// Descripteurs des panneaux compilés (`glfos_registry::descriptors()`).
    pub descriptors: Vec<&'static PanelDescriptor>,
    /// Handlers des actions root (`glfos_registry::handlers()`).
    pub handlers: Vec<Box<dyn PrivilegedHandler>>,
    /// Réglages.
    pub settings: Settings,
}

impl Context {
    /// Liste blanche dérivée du registre (§4.7, §5.2).
    pub fn whitelist(&self) -> Whitelist {
        Whitelist::new(&self.descriptors)
    }

    /// Handler d'un panneau.
    pub fn handler(&self, panel: &str) -> Option<&dyn PrivilegedHandler> {
        self.handlers
            .iter()
            .find(|h| h.panel_id() == panel)
            .map(|h| h.as_ref())
    }
}
