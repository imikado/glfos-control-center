use std::time::SystemTime;

/// Horloge (remplaçable dans les tests : attente de glf-update, rotation des
/// sauvegardes, horodatage de `last-apply.json`).
pub trait Clock: Send + Sync {
    /// Heure courante.
    fn now(&self) -> SystemTime;
}
