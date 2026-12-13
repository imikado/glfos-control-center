//! Domaine de la fonctionnalité `boot` : port du fichier de démarrage et
//! requêtes du helper, **sans E/S** (§4.1, §4.8).

use glfos_core::entity::{ApplyPlan, ApplyRequest, HelperCommand, PanelPlan};
use glfos_panel_api::RebuildMode;

use crate::privileged::SchedulerAction;
use crate::shared::BootChoice;
use crate::DESCRIPTOR;

/// Échec d'un accès au fichier de démarrage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// Authentification polkit annulée ou refusée : retour silencieux.
    Cancelled,
    /// Autre échec, message en anglais.
    Failed(String),
}

/// Contenu du fichier de démarrage (`None` : absent).
pub type BootRead = Result<Option<String>, StoreError>;

/// Fichier de démarrage : lecture sans droits, écriture par le helper.
///
/// **Bloquant** : à appeler hors du thread GTK.
pub trait BootStore: Send + Sync {
    /// Lit le fichier ; l'absence n'est pas une erreur.
    fn read(&self) -> BootRead;
    /// Enregistre ce choix (action `SetBootScheduler`).
    fn set(&self, choice: &BootChoice) -> Result<(), StoreError>;
    /// Revient au défaut (action `ClearBootScheduler`).
    fn clear(&self) -> Result<(), StoreError>;
}

/// Requête du helper (sous-commande `immediate`, §5.6) pour une action.
pub fn immediate_request(action: &SchedulerAction) -> ApplyRequest {
    ApplyRequest::new(
        HelperCommand::Immediate,
        ApplyPlan {
            rebuild: RebuildMode::None,
            wiring: vec![],
            panels: vec![PanelPlan {
                panel: DESCRIPTOR.id.to_owned(),
                data_version: DESCRIPTOR.data_version,
                files: vec![],
                actions: vec![action.to_value()],
            }],
            secrets: vec![],
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::Mode;

    #[test]
    fn request_is_immediate_without_files_or_rebuild() {
        let action = SchedulerAction::set(&BootChoice {
            sched: "scx_lavd".into(),
            mode: Mode::Gaming,
        });
        let request = immediate_request(&action);
        assert_eq!(request.command, HelperCommand::Immediate);
        assert_eq!(request.plan.rebuild, RebuildMode::None);
        assert!(request.plan.wiring.is_empty());
        assert_eq!(request.plan.panels.len(), 1);
        assert!(request.plan.panels[0].files.is_empty());
        request
            .plan
            .check_shape(&glfos_core::entity::PlanLimits::DEFAULT)
            .unwrap();
    }
}
