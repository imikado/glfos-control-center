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
use glfos_core::contract::{FileSystem, UpdateMonitor, UpdateStatus};
use glfos_core::usecase::{check_wiring, read_wiring, NixEditor};
use glfos_core::SystemPaths;
use glfos_panel_api::{Issue, PanelDescriptor, Severity};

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

/// Contrôle du branchement par les cas d'usage de `glfos-core`
/// (`read_wiring` puis `check_wiring`, §4.6, §5.8). Ne renvoie que les
/// problèmes qui bloquent l'application (privilèges, import `./GLF-Apps` à
/// ajouter à la main) ; les simples avertissements ne la bloquent pas.
#[cfg_attr(not(feature = "system"), allow(dead_code))]
pub fn wiring_issues(
    fs: &dyn FileSystem,
    paths: &SystemPaths,
    editor: &dyn NixEditor,
    descriptors: &[&'static PanelDescriptor],
) -> Vec<Issue> {
    let state = match read_wiring(fs, paths, descriptors) {
        Ok(state) => state,
        Err(e) => {
            return vec![Issue::error(gettext(
                "The system configuration cannot be read: changes cannot be applied.",
            ))
            .with_detail(e.to_string())]
        }
    };
    let report = check_wiring(&state, editor, fs, paths);
    let mut issues: Vec<Issue> = report
        .issues()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    for issue in &mut issues {
        issue.message = gettext(issue.message.as_str());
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
        let editor = glfos_nix::editor::GlfosNixEditor;
        let issues = wiring_issues(&fs, &paths, &editor, &[]);
        assert!(issues
            .iter()
            .any(|i| i.path.as_deref() == Some(paths.pkexec.as_path())));
        assert!(issues
            .iter()
            .any(|i| i.path.as_deref() == Some(paths.helper.as_path())));
        assert!(issues.iter().all(|i| i.severity == Severity::Error));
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
