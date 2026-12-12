use glfos_panel_api::{EventSink, Secret};

use super::PortError;
use crate::entity::{ApplyRequest, HelperExit};

/// Options d'exécution du helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExecutionOptions {
    /// `--dry-run` : tout sauf écrire et reconstruire (§5.2).
    pub dry_run: bool,
}

/// Issue d'une exécution du helper vue de l'interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionOutcome {
    /// Le helper s'est terminé avec ce code (voir aussi le dernier événement
    /// `result` reçu).
    Exited(HelperExit),
    /// pkexec a renvoyé `126` ou `127` : authentification annulée ou refusée.
    /// Aucun changement, aucun message d'erreur (§5.5, §5.8).
    AuthenticationCancelled,
    /// Fin anormale : code inconnu, signal, sortie interrompue.
    Abnormal(String),
}

/// Lancement du helper privilégié par `pkexec` (spec §5.1 étape 5, §5.2) :
/// chemin absolu du helper, plan et secrets sur l'entrée standard,
/// événements JSON Lines relayés vers `events` au fil de l'eau.
///
/// Bloquant pendant toute l'application : à appeler hors du thread GTK.
pub trait PrivilegedExecutor: Send + Sync {
    /// Lance le helper et attend sa fin.
    fn execute(
        &self,
        request: &ApplyRequest,
        secrets: &[Secret],
        options: ExecutionOptions,
        events: &mut dyn EventSink,
    ) -> Result<ExecutionOutcome, PortError>;
}
