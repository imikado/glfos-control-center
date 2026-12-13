//! Adaptateurs système : implémentations des ports de `glfos-core` (spec
//! §4.1, §4.2). C'est la seule crate du socle qui parle au système, en dehors
//! du helper.
//!
//! | Module | Port ou rôle | Côté |
//! |---|---|---|
//! | [`paths`] | [`SystemPaths`] depuis l'environnement (`GLFOS_CC_ROOT`, §8.3), bac à sable | tous |
//! | [`fs`] | [`FileSystem`](glfos_core::contract::FileSystem) : écriture atomique, `O_NOFOLLOW`, `openat` | helper (root), interface |
//! | [`command`] | programmes externes par chemin absolu fixé à la compilation, délai, sans shell | tous |
//! | [`nix_eval`] | [`NixEvaluator`](glfos_core::contract::NixEvaluator), [`NixFormatter`](glfos_core::contract::NixFormatter) | tous |
//! | [`users`] | [`SystemUsers`](glfos_core::contract::SystemUsers) (`/etc/passwd`, `/etc/group`) | tous |
//! | [`desktop`] | [`DesktopEnv`](glfos_core::contract::DesktopEnv) : bureau, signets GTK/KDE, raccourcis | **utilisateur seulement** |
//! | [`update_monitor`] | [`UpdateMonitor`](glfos_core::contract::UpdateMonitor) : glf-update en cours (§5.9) | helper, interface |
//! | [`dbus`] | client D-Bus générique (propriétés, méthodes), pour les panneaux | interface |
//! | [`connectivity`] | test de connexion avant d'appliquer (§5.8) | interface |
//! | [`disk_space`] | espace libre sur `/nix/store` et `/boot` (§5.8) | interface, helper |
//! | [`clock`] | [`Clock`](glfos_core::contract::Clock) | tous |
//! | [`executor`] | [`PrivilegedExecutor`](glfos_core::contract::PrivilegedExecutor) : `pkexec` + helper | interface |
//!
//! **Toutes les fonctions de cette crate peuvent bloquer** (fichiers,
//! processus, D-Bus, réseau) : elles s'appellent depuis une `LoadJob`, un
//! `gio::spawn_blocking` ou le helper, **jamais depuis le thread GTK** (§7).
//!
//! Aucune dépendance GTK ni glib : le helper root en dépend (§5.2, §8.1).

pub mod clock;
pub mod command;
pub mod connectivity;
pub mod dbus;
pub mod desktop;
pub mod disk_space;
pub mod executor;
pub mod fs;
pub mod nix_eval;
pub mod paths;
pub mod update_monitor;
pub mod users;

#[cfg(test)]
mod test_util;

use std::sync::Arc;

use glfos_core::contract::{Ports, RunMode};
use glfos_core::SystemPaths;

/// Ports du vrai système (ou du bac à sable `GLFOS_CC_ROOT`) pour
/// l'**interface** : lectures qui suivent les liens, bureau de la session,
/// helper lancé par `pkexec`.
///
/// Racine de composition : `crates/app` (mode [`RunMode::System`]).
pub fn user_ports(paths: SystemPaths) -> Ports {
    Ports {
        mode: RunMode::System,
        fs: Arc::new(fs::LocalFileSystem::for_user()),
        nix: Arc::new(nix_eval::NixCli::new()),
        formatter: Arc::new(nix_eval::Nixfmt::new()),
        executor: Arc::new(executor::PkexecExecutor::new(&paths)),
        users: Arc::new(users::EtcUsers::new(&paths)),
        desktop: Arc::new(desktop::SessionDesktop::from_env(&paths)),
        clock: Arc::new(clock::SystemClock),
        updates: Arc::new(update_monitor::GlfUpdateMonitor::new(&paths)),
        dry_run: false,
        demo_scenario: String::new(),
        paths,
    }
}

/// Ports du **helper** (root) : aucun lien symbolique suivi, pas de bureau ni
/// de `pkexec` (leurs ports renvoient `NotImplemented`).
pub fn helper_ports(paths: SystemPaths) -> Ports {
    let mut ports = Ports::unimplemented(paths.clone());
    ports.fs = Arc::new(fs::LocalFileSystem::strict());
    ports.nix = Arc::new(nix_eval::NixCli::new());
    ports.formatter = Arc::new(nix_eval::Nixfmt::new());
    ports.users = Arc::new(users::EtcUsers::new(&paths));
    ports.clock = Arc::new(clock::SystemClock);
    ports.updates = Arc::new(update_monitor::GlfUpdateMonitor::new(&paths));
    ports
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_can_be_built_in_a_sandbox() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = SystemPaths::under_root(tmp.path());
        let ports = user_ports(paths.clone());
        assert_eq!(ports.paths, paths);
        assert_eq!(ports.mode, RunMode::System);
        let helper = helper_ports(paths);
        assert!(helper
            .fs
            .read(&tmp.path().join("missing"))
            .unwrap()
            .is_none());
    }
}
