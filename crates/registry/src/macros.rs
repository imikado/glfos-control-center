//! La macro d'inscription `glfos_panels!`, côté sans GTK (spec §4.7).

/// Produit les registres sans GTK à partir de la liste de `panels.rs`.
///
/// Les attributs placés devant une ligne (en pratique
/// `#[cfg(feature = "<id>")]`) s'appliquent à tout ce que la macro génère
/// pour ce panneau. Fonctions générées (dans l'ordre d'inscription) :
/// `descriptors()`, `backends(&Ports)`, `handlers()`, `check_registry()`, et
/// le module `cores` qui réexporte les crates `core` inscrites (utilisé par
/// `glfos-registry-views`).
///
/// Chaque crate `core` doit exposer `descriptor()`, `type Backend`,
/// `backend(&Ports)` et `privileged_handler()` (voir `glfos-panel-api`) : un
/// oubli est une erreur de compilation.
macro_rules! glfos_panels {
    ($( $(#[$meta:meta])* $id:ident => $core:ident, $ui:ident; )*) => {
        /// Crates `core` des panneaux inscrits (pour `glfos-registry-views`).
        pub mod cores {
            $( $(#[$meta])* pub use $core; )*
        }

        /// Descripteurs des panneaux compilés, dans l'ordre d'inscription.
        #[allow(unused_mut)]
        pub fn descriptors() -> Vec<&'static PanelDescriptor> {
            let mut out = Vec::new();
            $( $(#[$meta])* out.push($core::descriptor()); )*
            out
        }

        /// Backends des panneaux compilés, construits avec `ports`.
        #[allow(unused_mut, unused_variables)]
        pub fn backends(ports: &Ports) -> Vec<Box<dyn PanelBackend>> {
            let mut out: Vec<Box<dyn PanelBackend>> = Vec::new();
            $( $(#[$meta])* out.push(Box::new($core::backend(ports))); )*
            out
        }

        /// Handlers des actions root des panneaux qui en ont, pour le helper.
        #[allow(unused_mut)]
        pub fn handlers() -> Vec<Box<dyn PrivilegedHandler>> {
            let mut out = Vec::new();
            $( $(#[$meta])* {
                if let Some(handler) = $core::privileged_handler() {
                    out.push(handler);
                }
            } )*
            out
        }

        /// Vérifie l'inscription : identifiant de la ligne = identifiant du
        /// descripteur, identifiants uniques, descripteurs valides, chaque
        /// handler rattaché au bon panneau.
        #[allow(unused_mut)]
        pub fn check_registry() -> Result<(), String> {
            let mut seen = std::collections::BTreeSet::new();
            $( $(#[$meta])* {
                let descriptor = $core::descriptor();
                let declared = stringify!($id).replace('_', "-");
                if descriptor.id != declared {
                    return Err(format!(
                        "registry line {:?} does not match descriptor id {:?}",
                        stringify!($id),
                        descriptor.id
                    ));
                }
                descriptor.check()?;
                if !seen.insert(descriptor.id) {
                    return Err(format!("panel {:?} registered twice", descriptor.id));
                }
                if let Some(handler) = $core::privileged_handler() {
                    if handler.panel_id() != descriptor.id {
                        return Err(format!(
                            "handler of panel {:?} reports panel id {:?}",
                            descriptor.id,
                            handler.panel_id()
                        ));
                    }
                }
            } )*
            Ok(())
        }
    };
}
