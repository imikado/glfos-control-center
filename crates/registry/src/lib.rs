//! Registre des panneaux compilés, **sans GTK** (spec §4.7).
//!
//! La liste des panneaux est dans `src/panels.rs`, seul point d'inscription,
//! partagé avec `glfos-registry-views` (`views/`), qui produit `views()` pour
//! l'application. Deux crates plutôt qu'une feature `gtk` : Cargo unifie les
//! features dans un même build, et le helper se retrouverait lié à GTK (§4.2).
//!
//! - [`descriptors`], [`backends`], [`handlers`] : helper, pipeline, tests ;
//! - [`check_registry`] : cohérence de l'inscription.

#[macro_use]
mod macros;

use glfos_core::contract::Ports;
use glfos_panel_api::{PanelBackend, PanelDescriptor, PrivilegedHandler};

include!("panels.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_core::SystemPaths;

    #[test]
    fn registry_is_consistent() {
        check_registry().unwrap();
    }

    #[test]
    fn registries_have_one_entry_per_panel() {
        let ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
        let descriptors = descriptors();
        let backends = backends(&ports);
        assert_eq!(descriptors.len(), backends.len());
        for (descriptor, backend) in descriptors.iter().zip(&backends) {
            assert_eq!(descriptor.id, backend.descriptor().id);
        }
        assert!(handlers().len() <= descriptors.len());
    }

    /// Les actions de l'exemple documenté du protocole sont acceptées par le
    /// handler du panneau émetteur, et une action inconnue est refusée.
    #[cfg(feature = "demo")]
    #[test]
    fn documented_plan_actions_are_accepted_by_handlers() {
        use glfos_core::entity::{decode_helper_input, PlanLimits};
        let pretty = include_str!("../../../docs/protocol/examples/plan-valid.json");
        let value: serde_json::Value = serde_json::from_str(pretty).unwrap();
        let mut input = serde_json::to_vec(&value).unwrap();
        input.extend_from_slice(b"\n{\"id\":\"demo:pin\",\"value\":\"1234\"}\n");
        let (request, secrets) = decode_helper_input(&input, &PlanLimits::DEFAULT).unwrap();
        let handlers = handlers();
        for panel in &request.plan.panels {
            let handler = handlers
                .iter()
                .find(|h| h.panel_id() == panel.panel)
                .unwrap();
            for action in &panel.actions {
                assert!(handler.parse(action, &secrets).is_ok(), "{action}");
            }
            let unknown = serde_json::json!({"type": "rm_rf", "path": "/"});
            assert!(handler.parse(&unknown, &secrets).is_err());
        }
    }

    #[cfg(feature = "demo")]
    #[test]
    fn demo_is_registered() {
        assert!(descriptors().iter().any(|d| d.id == "demo"));
        assert!(handlers().iter().any(|h| h.panel_id() == "demo"));
    }
}
