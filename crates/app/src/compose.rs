//! Racine de composition (spec §4.1, §4.2) : ports, vérifications et mode
//! d'exécution choisis une fois au lancement.
//!
//! - `--demo` : adaptateurs en mémoire ([`crate::demo`]), aucun accès au système ;
//! - sinon : adaptateurs de `glfos-system` (`user_ports`), derrière la
//!   feature `system` (par défaut).
//!   Sans elle, l'interface démarre mais refuse d'appliquer (bandeau).

use std::sync::Arc;

use glfos_core::contract::Ports;
use glfos_core::usecase::NixEditor;
use glfos_core::SystemPaths;
use glfos_panel_api::Issue;

use crate::cli::Options;
use crate::demo::{self, Scenario};
use crate::preflight::{Preflight, SpaceShortage};

/// Ce que la fenêtre reçoit de la racine de composition.
pub struct Composition {
    /// Ports partagés avec les panneaux.
    pub ports: Ports,
    /// Vérifications avant le mot de passe.
    pub preflight: Arc<dyn Preflight>,
    /// Éditeur Nix partagé avec le helper (§4.6).
    pub editor: Arc<dyn NixEditor>,
    /// Scénario du mode démonstration (`None` hors `--demo`).
    pub demo: Option<Scenario>,
    /// `--dry-run` transmis au helper.
    pub dry_run: bool,
}

impl Composition {
    /// Vrai si aucune action ne doit toucher la vraie machine (démo ou bac à
    /// sable `GLFOS_CC_ROOT`) : le redémarrage est alors simulé.
    pub fn is_simulated(&self) -> bool {
        self.demo.is_some() || self.ports.paths.is_sandboxed()
    }
}

/// Compose l'application selon les options.
pub fn compose(options: &Options) -> Composition {
    if options.demo {
        let scenario = Scenario::from_env();
        tracing::info!(?scenario, "demonstration mode");
        let mut ports = demo::ports(&scenario);
        ports.dry_run = options.dry_run;
        return Composition {
            ports,
            preflight: Arc::new(demo::DemoPreflight::new(&scenario)),
            editor: Arc::new(glfos_nix::editor::GlfosNixEditor),
            demo: Some(scenario),
            dry_run: options.dry_run,
        };
    }
    let (mut ports, preflight) = system();
    ports.dry_run = options.dry_run;
    Composition {
        ports,
        preflight,
        editor: Arc::new(glfos_nix::editor::GlfosNixEditor),
        demo: None,
        dry_run: options.dry_run,
    }
}

#[cfg(feature = "system")]
fn system() -> (Ports, Arc<dyn Preflight>) {
    let paths = glfos_system::paths::from_process_env();
    let ports = glfos_system::user_ports(paths.clone());
    let preflight = Arc::new(system_preflight::SystemPreflight {
        fs: ports.fs.clone(),
        paths,
        editor: Arc::new(glfos_nix::editor::GlfosNixEditor),
    });
    (ports, preflight)
}

#[cfg(not(feature = "system"))]
fn system() -> (Ports, Arc<dyn Preflight>) {
    tracing::warn!("built without the `system` feature: changes cannot be applied");
    let paths = SystemPaths::from_env(|name| std::env::var_os(name));
    (Ports::unimplemented(paths), Arc::new(NoAdapters))
}

/// Préflight d'un binaire compilé sans `glfos-system`.
#[cfg(not(feature = "system"))]
struct NoAdapters;

#[cfg(not(feature = "system"))]
impl Preflight for NoAdapters {
    fn disk_space(&self) -> Result<Vec<SpaceShortage>, String> {
        Err("system adapters not compiled in".into())
    }
    fn connectivity(&self) -> Result<(), String> {
        Err("system adapters not compiled in".into())
    }
    fn wiring(&self) -> Vec<Issue> {
        vec![Issue::error(
            "This build has no system adapters (feature `system`): changes cannot be applied.",
        )]
    }
}

#[cfg(feature = "system")]
mod system_preflight {
    use super::*;
    use glfos_core::contract::FileSystem;
    use glfos_system::connectivity::{Connectivity, ConnectivityChecker};
    use glfos_system::disk_space::DiskSpaceChecker;

    pub struct SystemPreflight {
        pub fs: Arc<dyn FileSystem>,
        pub paths: SystemPaths,
        pub editor: Arc<dyn NixEditor>,
    }

    impl Preflight for SystemPreflight {
        fn disk_space(&self) -> Result<Vec<SpaceShortage>, String> {
            let checker = DiskSpaceChecker::new(&self.paths);
            let mut out = Vec::new();
            for check in [checker.check_nix_store(), checker.check_boot()] {
                let check = check.map_err(|e| e.to_string())?;
                if !check.is_enough() {
                    out.push(SpaceShortage {
                        path: check.path,
                        available: check.available,
                        required: check.required,
                    });
                }
            }
            Ok(out)
        }

        fn connectivity(&self) -> Result<(), String> {
            // Bac à sable de test : pas d'appel réseau (COMMON §4).
            if self.paths.is_sandboxed() {
                tracing::info!("sandbox: connectivity test skipped");
                return Ok(());
            }
            match ConnectivityChecker::default().check() {
                Connectivity::Online => Ok(()),
                Connectivity::Offline(reason) => Err(reason),
            }
        }

        fn wiring(&self) -> Vec<Issue> {
            crate::preflight::wiring_issues(
                self.fs.as_ref(),
                &self.paths,
                self.editor.as_ref(),
                &glfos_registry::descriptors(),
            )
        }
    }
}

/// Vrai si ce résultat de `last-apply.json` n'a pas encore été montré ; le
/// marque comme vu (bloquant : hors du thread GTK). En démo ou bac à sable, rien n'est écrit dans `$HOME`.
pub fn last_apply_unseen(simulated: bool, key: &str) -> bool {
    if simulated {
        return true;
    }
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/state"))
        });
    let Some(state) = state else {
        return true;
    };
    let path = state.join("glfos-control-center").join("last-apply-seen");
    if std::fs::read_to_string(&path).is_ok_and(|seen| seen.trim() == key) {
        return false;
    }
    // Échec d'écriture sans gravité : le résultat sera remontré au prochain lancement.
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&path, key);
    true
}
