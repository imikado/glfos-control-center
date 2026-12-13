//! Vérifications avant de demander le mot de passe (spec §5.8, §5.9) :
//! espace disque, réseau, branchement (pkexec, helper), glf-update.
//!
//! L'espace disque et le réseau ne sont pas des ports de `glfos-core` : ce
//! module en fait un petit port de l'application ([`Preflight`]), implémenté
//! par `glfos-system` en mode système et par une doublure en mode `--demo`.
//! **Toutes les méthodes peuvent bloquer** : appelées hors du thread GTK.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gettextrs::gettext;
use glfos_core::contract::{FileKind, FileSystem, UpdateMonitor, UpdateStatus};
use glfos_core::SystemPaths;
use glfos_panel_api::Issue;

/// Manque de place sur un système de fichiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceShortage {
    /// Chemin vérifié (`/nix/store`, `/boot`).
    pub path: PathBuf,
    /// Octets disponibles.
    pub available: u64,
    /// Octets nécessaires.
    pub required: u64,
}

/// Vérifications propres à l'interface.
pub trait Preflight: Send + Sync {
    /// Espace libre sur `/nix/store` (10 Gio, seuil de glf-update) et `/boot`
    /// (une génération). Liste vide si tout va bien.
    fn disk_space(&self) -> Result<Vec<SpaceShortage>, String>;

    /// Test de connexion : `Err(raison)` hors ligne (glf-update 1.5.0 attend
    /// Internet jusqu'à 10 min, §5.5).
    fn connectivity(&self) -> Result<(), String>;

    /// Branchement : pkexec et helper présents (§5.8 « `check_wiring` »).
    /// Liste vide si l'application est possible.
    fn wiring(&self) -> Vec<Issue>;
}

/// Résultat des vérifications faites au clic sur **Appliquer**.
#[derive(Debug, Clone)]
pub struct PreflightReport {
    /// État de glf-update.
    pub update: Result<UpdateStatus, String>,
    /// Espace disque.
    pub space: Result<Vec<SpaceShortage>, String>,
    /// Connexion.
    pub online: Result<(), String>,
    /// Branchement.
    pub wiring: Vec<Issue>,
}

/// Lance toutes les vérifications (bloquant).
pub fn run(preflight: &Arc<dyn Preflight>, updates: &Arc<dyn UpdateMonitor>) -> PreflightReport {
    PreflightReport {
        update: updates.status().map_err(|e| e.to_string()),
        wiring: preflight.wiring(),
        space: preflight.disk_space(),
        online: preflight.connectivity(),
    }
}

/// Délai sous lequel une mise à jour automatique prévue est signalée (§5.9).
pub const UPDATE_SOON: Duration = Duration::from_secs(10 * 60);

/// Heure de la prochaine mise à jour automatique si elle démarre dans moins
/// de 10 min.
pub fn update_soon(status: &UpdateStatus, now: SystemTime) -> Option<SystemTime> {
    let next = status.next_automatic?;
    let delay = next.duration_since(now).unwrap_or(Duration::ZERO);
    (delay <= UPDATE_SOON).then_some(next)
}

/// Message d'un manque de place, avec la suggestion de nettoyage (§5.8).
pub fn space_message(shortages: &[SpaceShortage]) -> String {
    let mut lines: Vec<String> = shortages
        .iter()
        .map(|s| {
            gettext("{path}: {available} free, {required} needed")
                .replace("{path}", &s.path.display().to_string())
                .replace("{available}", &gtk::glib::format_size(s.available))
                .replace("{required}", &gtk::glib::format_size(s.required))
        })
        .collect();
    lines.push(gettext(
        "Free some space, for example by removing old system generations, then apply again.",
    ));
    lines.join("\n")
}

/// Vérification minimale du branchement, d'ici le `check_wiring` des cas
/// d'usage de `glfos-core` (IMPL-03) : pkexec et helper présents, pkexec
/// setuid root sur un vrai système (pas dans un bac à sable de test).
#[cfg_attr(not(feature = "system"), allow(dead_code))]
pub fn basic_wiring(fs: &dyn FileSystem, paths: &SystemPaths) -> Vec<Issue> {
    let mut issues = Vec::new();
    match fs.metadata(&paths.pkexec) {
        Ok(Some(info)) if info.kind != FileKind::Dir => {
            let setuid_root = info.mode & 0o4000 != 0 && info.uid == 0;
            if !paths.is_sandboxed() && !setuid_root {
                issues.push(
                    Issue::error(gettext(
                        "pkexec is not installed setuid root: changes cannot be applied.",
                    ))
                    .with_path(paths.pkexec.clone()),
                );
            }
        }
        Ok(_) => issues.push(
            Issue::error(gettext(
                "pkexec is missing: changes cannot be applied (is polkit installed?).",
            ))
            .with_path(paths.pkexec.clone()),
        ),
        Err(e) => issues.push(
            Issue::error(gettext(
                "pkexec cannot be checked: changes cannot be applied.",
            ))
            .with_path(paths.pkexec.clone())
            .with_detail(e.to_string()),
        ),
    }
    match fs.metadata(&paths.helper) {
        Ok(Some(_)) => {}
        Ok(None) => issues.push(
            Issue::error(gettext("The privileged helper of the Control Center is missing: changes cannot be applied."))
                .with_path(paths.helper.clone()),
        ),
        Err(e) => issues.push(
            Issue::error(gettext("The privileged helper cannot be checked: changes cannot be applied."))
                .with_path(paths.helper.clone())
                .with_detail(e.to_string()),
        ),
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::MemoryFs;

    #[test]
    fn wiring_reports_missing_pkexec_and_helper() {
        let fs = MemoryFs::default();
        let paths = SystemPaths::under_root("/sandbox");
        let issues = basic_wiring(&fs, &paths);
        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0].path.as_deref(), Some(paths.pkexec.as_path()));
        fs.write_atomic(&paths.pkexec, b"#!fake", 0o755).unwrap();
        fs.write_atomic(&paths.helper, b"bin", 0o755).unwrap();
        // Bac à sable : pas d'exigence setuid.
        assert!(basic_wiring(&fs, &paths).is_empty());
        // Vrai système : pkexec doit être setuid root (MemoryFs dit 0o644).
        let real = SystemPaths::system();
        fs.write_atomic(&real.pkexec, b"x", 0o755).unwrap();
        fs.write_atomic(&real.helper, b"x", 0o755).unwrap();
        assert_eq!(basic_wiring(&fs, &real).len(), 1);
    }

    #[test]
    fn update_soon_window() {
        let now = SystemTime::now();
        let mut status = UpdateStatus::default();
        assert_eq!(update_soon(&status, now), None);
        status.next_automatic = Some(now + Duration::from_secs(300));
        assert!(update_soon(&status, now).is_some());
        status.next_automatic = Some(now + Duration::from_secs(3600));
        assert_eq!(update_soon(&status, now), None);
    }
}
