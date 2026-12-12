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

    #[cfg(feature = "demo")]
    #[test]
    fn demo_is_registered() {
        assert!(descriptors().iter().any(|d| d.id == "demo"));
        assert!(handlers().iter().any(|h| h.panel_id() == "demo"));
    }
}
