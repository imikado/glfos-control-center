use std::time::SystemTime;

use super::PortError;

/// Mise à jour glf-update en cours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningUpdate {
    /// Vrai si c'est la mise à jour automatique (`glfos-update.service` actif) ;
    /// faux pour un glf-update lancé à la main ou par un autre outil.
    pub automatic: bool,
    /// Début (`ExecMainStartTimestamp` du service), si connu.
    pub since: Option<SystemTime>,
    /// Dernières lignes de `/var/log/glfos-update.log` (progression, facultatif).
    pub progress: Vec<String>,
}

/// Résultat de la dernière mise à jour (`/var/lib/glfos/last-rebuild-status`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LastRebuild {
    /// Succès.
    Success,
    /// Échec, avec le contenu brut du fichier d'état.
    Failure(String),
    /// Contenu non reconnu.
    Unknown(String),
}

/// État de glf-update vu par le Control Center (spec §5.9).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateStatus {
    /// `Some` si un glf-update **tient son verrou** (`/proc/locks`, source qui
    /// fait foi).
    pub running: Option<RunningUpdate>,
    /// Prochaine mise à jour automatique (`glfos-update.timer`).
    pub next_automatic: Option<SystemTime>,
    /// Résultat de la dernière mise à jour terminée.
    pub last_result: Option<LastRebuild>,
}

/// Détection d'une mise à jour glf-update, **sans droits et sans jamais
/// prendre le verrou de glf-update** (spec §5.9) : `/proc/locks` + inode de
/// `/run/lock/glf-update.lock`, D-Bus systemd, fichiers d'état.
pub trait UpdateMonitor: Send + Sync {
    /// Vérification rapide : un glf-update tient-il son verrou ?
    /// (seule source utilisée par le helper avant d'écrire, §5.9).
    fn lock_held(&self) -> Result<bool, PortError>;

    /// État complet (bandeau, dialogue « Mise à jour en cours », §5.9).
    fn status(&self) -> Result<UpdateStatus, PortError>;
}
