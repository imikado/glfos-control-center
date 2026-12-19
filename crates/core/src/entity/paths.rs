//! Chemins système, déplaçables sous un dossier de test (spec §8.3).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use glfos_panel_api::NixosPath;

/// Variable d'environnement : racine de toute l'arborescence système
/// (`/etc/nixos`, `/var/lib`, `/run`…), pour les tests et le développement.
pub const ENV_ROOT: &str = "GLFOS_CC_ROOT";
/// Variable d'environnement : chemin de glf-update (faux glf-update des tests).
pub const ENV_GLF_UPDATE: &str = "GLFOS_CC_GLF_UPDATE";
/// Variable d'environnement : chemin de pkexec (faux pkexec des tests).
pub const ENV_PKEXEC: &str = "GLFOS_CC_PKEXEC";
/// Variable d'environnement : chemin du helper (aussi fixé à la compilation, §9).
pub const ENV_HELPER: &str = "GLFOS_CC_HELPER";

/// Tous les chemins système utilisés par le Control Center, injectés partout
/// où l'on touche au système (spec §8.3). Aucun code ne doit écrire un chemin
/// système en dur ailleurs.
///
/// Structure pure (sans E/S) : la lecture des variables d'environnement est
/// faite par l'appelant ([`SystemPaths::from_env`] reçoit une fonction de
/// lecture). **Dans le helper**, les surcharges ne sont acceptées que dans un
/// binaire de test (`cfg(test)` ou feature `testing`), jamais dans le paquet
/// livré (§8.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemPaths {
    /// Racine (`/`, ou dossier temporaire avec `GLFOS_CC_ROOT`).
    pub root: PathBuf,
    /// `/etc/nixos` : configuration (flake de type chemin, copié dans le store).
    pub etc_nixos: PathBuf,
    /// `/var/lib/glfos-control-center` : état du Control Center (`0700`).
    pub state_dir: PathBuf,
    /// `/run/glfos-control-center` : verrou du helper.
    pub run_dir: PathBuf,
    /// `/run/glf-customizer` : seule racine de dossier préparé acceptée par
    /// glf-update 1.5.0 (§5.1, §5.5).
    pub staging_root: PathBuf,
    /// `/run/current-system/sw/bin/glf-update`, jamais via `PATH` (§5.5).
    pub glf_update: PathBuf,
    /// `/run/lock/glf-update.lock` : verrou de glf-update (§5.9).
    pub glf_update_lock: PathBuf,
    /// `/var/lib/glfos/last-rebuild-status` (§5.9).
    pub glf_update_status: PathBuf,
    /// `/var/log/glfos-update.log` (§5.9).
    pub glf_update_log: PathBuf,
    /// `/etc/glf/customizer` : `catalog.json`, `advanced.json` (lecture seule, §4.6).
    pub glf_customizer_catalog_dir: PathBuf,
    /// `/var/lib/glf-customizer/accounts` : empreintes de mots de passe (§4.6).
    pub glf_customizer_accounts_dir: PathBuf,
    /// `/var/lib/nix-samba/pending-passwords` (§4.6).
    pub samba_pending_passwords_dir: PathBuf,
    /// `/var/lib/glf-scx/config.toml` : ordonnanceur au démarrage (§4.6, §11 q. 5).
    pub glf_scx_config: PathBuf,
    /// `/etc/passwd`.
    pub passwd: PathBuf,
    /// `/etc/group`.
    pub group: PathBuf,
    /// `/run/current-system` : génération courante.
    pub current_system: PathBuf,
    /// `/run/wrappers/bin/pkexec` (setuid).
    pub pkexec: PathBuf,
    /// Helper privilégié, chemin déclaré dans la policy polkit (§5.2, §9).
    pub helper: PathBuf,
    /// `/proc/locks` : détection du verrou de glf-update sans le prendre (§5.9).
    /// Jamais déplacé sous la racine : un vrai `flock` posé par un test y apparaît.
    pub proc_locks: PathBuf,
}

/// Chemin par défaut du helper quand rien n'est fixé à la compilation.
pub const FALLBACK_HELPER: &str = "/run/current-system/sw/libexec/glfos-control-center-helper";

/// Chemin du helper : celui fixé à la compilation par le paquet (chemin du
/// store, identique à celui de la policy polkit), sinon le repli ci-dessus.
/// `/run/current-system/sw/libexec` n'existe pas sur GLF OS 26.11.
pub const DEFAULT_HELPER: &str = match option_env!("GLFOS_CC_HELPER") {
    Some(p) if !p.is_empty() => p,
    _ => FALLBACK_HELPER,
};

impl Default for SystemPaths {
    fn default() -> Self {
        SystemPaths::under_root("/")
    }
}

impl SystemPaths {
    /// Chemins d'un système réel (racine `/`).
    pub fn system() -> Self {
        SystemPaths::default()
    }

    /// Tous les chemins système déplacés sous `root` (sauf `proc_locks`).
    pub fn under_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let at = |system: &str| join_under(&root, Path::new(system));
        SystemPaths {
            etc_nixos: at("/etc/nixos"),
            state_dir: at("/var/lib/glfos-control-center"),
            run_dir: at("/run/glfos-control-center"),
            staging_root: at("/run/glf-customizer"),
            glf_update: at("/run/current-system/sw/bin/glf-update"),
            glf_update_lock: at("/run/lock/glf-update.lock"),
            glf_update_status: at("/var/lib/glfos/last-rebuild-status"),
            glf_update_log: at("/var/log/glfos-update.log"),
            glf_customizer_catalog_dir: at("/etc/glf/customizer"),
            glf_customizer_accounts_dir: at("/var/lib/glf-customizer/accounts"),
            samba_pending_passwords_dir: at("/var/lib/nix-samba/pending-passwords"),
            glf_scx_config: at("/var/lib/glf-scx/config.toml"),
            passwd: at("/etc/passwd"),
            group: at("/etc/group"),
            current_system: at("/run/current-system"),
            pkexec: at("/run/wrappers/bin/pkexec"),
            helper: PathBuf::from(DEFAULT_HELPER),
            proc_locks: PathBuf::from("/proc/locks"),
            root,
        }
    }

    /// Chemins à partir de variables d'environnement `GLFOS_CC_*` lues par
    /// `lookup` (en production : `std::env::var_os`). Sans `GLFOS_CC_ROOT`,
    /// la racine est `/`. Une valeur vide est ignorée.
    pub fn from_env(lookup: impl Fn(&str) -> Option<OsString>) -> Self {
        let get = |name: &str| lookup(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let mut paths = match get(ENV_ROOT) {
            Some(root) => SystemPaths::under_root(root),
            None => SystemPaths::system(),
        };
        if let Some(p) = get(ENV_GLF_UPDATE) {
            paths.glf_update = p;
        }
        if let Some(p) = get(ENV_PKEXEC) {
            paths.pkexec = p;
        }
        if let Some(p) = get(ENV_HELPER) {
            paths.helper = p;
        }
        paths
    }

    /// Vrai si la racine n'est pas `/` (bac à sable de test).
    pub fn is_sandboxed(&self) -> bool {
        self.root != Path::new("/")
    }

    /// Chemin réel d'un chemin système absolu (`/var/lib/x` → `<root>/var/lib/x`).
    pub fn resolve(&self, system_path: &Path) -> PathBuf {
        join_under(&self.root, system_path)
    }

    /// Chemin réel d'un fichier de `/etc/nixos`.
    pub fn nixos_file(&self, path: &NixosPath) -> PathBuf {
        self.etc_nixos.join(path.as_str())
    }

    /// `/etc/nixos/customConfig`.
    pub fn custom_config(&self) -> PathBuf {
        self.etc_nixos.join("customConfig")
    }

    /// `/etc/nixos/customConfig/GLF-Apps` : zone réservée (§4.6).
    pub fn glf_apps(&self) -> PathBuf {
        self.etc_nixos.join(glfos_panel_api::GLF_APPS_DIR)
    }

    /// `/var/lib/glfos-control-center/backups` (`0700`, rotation sur 10, §4.6).
    pub fn backups_dir(&self) -> PathBuf {
        self.state_dir.join("backups")
    }

    /// `/var/lib/glfos-control-center/journal.json` (§5.1, §5.8).
    pub fn journal(&self) -> PathBuf {
        self.state_dir.join("journal.json")
    }

    /// `/var/lib/glfos-control-center/last-apply.json` (§5.8).
    pub fn last_apply(&self) -> PathBuf {
        self.state_dir.join("last-apply.json")
    }

    /// `/run/glfos-control-center/lock` : verrou exclusif du helper (§5.8).
    pub fn helper_lock(&self) -> PathBuf {
        self.run_dir.join("lock")
    }
}

/// `root` + `system_path` privé de son `/` initial et de ses composants `..`.
fn join_under(root: &Path, system_path: &Path) -> PathBuf {
    let mut out = root.to_path_buf();
    for component in system_path.components() {
        if let std::path::Component::Normal(part) = component {
            out.push(part);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_helper_follows_compile_time_value() {
        // Sans GLFOS_CC_HELPER à la compilation : repli ; sinon : la valeur du paquet.
        let expected = option_env!("GLFOS_CC_HELPER")
            .filter(|p| !p.is_empty())
            .unwrap_or(FALLBACK_HELPER);
        assert_eq!(DEFAULT_HELPER, expected);
        assert_eq!(SystemPaths::system().helper, Path::new(expected));
    }

    #[test]
    fn system_paths() {
        let p = SystemPaths::system();
        assert!(!p.is_sandboxed());
        assert_eq!(p.etc_nixos, Path::new("/etc/nixos"));
        assert_eq!(p.glf_apps(), Path::new("/etc/nixos/customConfig/GLF-Apps"));
        assert_eq!(p.helper_lock(), Path::new("/run/glfos-control-center/lock"));
        assert_eq!(
            p.glf_update,
            Path::new("/run/current-system/sw/bin/glf-update")
        );
    }

    #[test]
    fn sandboxed_paths() {
        let p = SystemPaths::under_root("/tmp/sandbox");
        assert!(p.is_sandboxed());
        assert_eq!(p.etc_nixos, Path::new("/tmp/sandbox/etc/nixos"));
        assert_eq!(
            p.resolve(Path::new("/var/lib/glf-scx/config.toml")),
            Path::new("/tmp/sandbox/var/lib/glf-scx/config.toml")
        );
        assert_eq!(
            p.resolve(Path::new("/../../etc/shadow")),
            Path::new("/tmp/sandbox/etc/shadow")
        );
        assert_eq!(p.proc_locks, Path::new("/proc/locks"));
        let file = NixosPath::new("customConfig/default.nix").unwrap();
        assert_eq!(
            p.nixos_file(&file),
            Path::new("/tmp/sandbox/etc/nixos/customConfig/default.nix")
        );
    }

    #[test]
    fn from_env_overrides() {
        let env = |name: &str| match name {
            ENV_ROOT => Some(OsString::from("/tmp/r")),
            ENV_GLF_UPDATE => Some(OsString::from("/tmp/fake-glf-update")),
            ENV_PKEXEC => Some(OsString::new()),
            _ => None,
        };
        let p = SystemPaths::from_env(env);
        assert_eq!(p.root, Path::new("/tmp/r"));
        assert_eq!(p.glf_update, Path::new("/tmp/fake-glf-update"));
        assert_eq!(p.pkexec, Path::new("/tmp/r/run/wrappers/bin/pkexec"));
        assert_eq!(SystemPaths::from_env(|_| None), SystemPaths::system());
    }
}
