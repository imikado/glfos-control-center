//! Métier d'un panneau, sans GTK (spec §4.3).

use std::any::Any;
use std::fmt;

use crate::change::{ChangeDescription, ValidationError};
use crate::contribution::Contribution;
use crate::descriptor::PanelDescriptor;
use crate::error::PanelError;
use crate::migration::Migration;
use crate::status::{Availability, Issue};

/// Données produites par une [`LoadJob`] sur le thread de travail, puis
/// remises au backend par [`PanelBackend::on_loaded`] sur le thread GTK.
///
/// Le type concret appartient au panneau ; `Loaded` le transporte sans que
/// la fenêtre principale le connaisse.
pub struct Loaded(Box<dyn Any + Send>);

impl Loaded {
    /// Emballe les données lues par le panneau.
    pub fn new<T: Any + Send>(data: T) -> Self {
        Loaded(Box::new(data))
    }

    /// Récupère les données ; [`PanelError::UnexpectedLoaded`] si le type ne
    /// correspond pas (bogue du panneau).
    pub fn downcast<T: Any + Send>(self) -> Result<T, PanelError> {
        self.0
            .downcast::<T>()
            .map(|boxed| *boxed)
            .map_err(|_| PanelError::UnexpectedLoaded)
    }
}

impl fmt::Debug for Loaded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Loaded(..)")
    }
}

/// Tâche de lecture d'un panneau (fichiers, `lsblk`, D-Bus…) : `Send`,
/// exécutée par un thread de travail (`gio::spawn_blocking`). Elle ne touche
/// pas au backend et renvoie des données (spec §4.3, §7).
pub type LoadJob = Box<dyn FnOnce() -> Result<Loaded, PanelError> + Send>;

/// Métier d'un panneau, sans GTK : testable seul, utilisable par le helper
/// (spec §4.3).
///
/// Vit sur le thread GTK (`Rc<RefCell<…>>`) : **aucune E/S dans ses
/// méthodes**, sauf via la tâche [`load_job`](PanelBackend::load_job),
/// exécutée hors du thread GTK.
///
/// Cycle de vie, piloté par la fenêtre principale :
/// 1. `load_job()` est lancée sur un thread de travail, le panneau affiche
///    « chargement » ;
/// 2. `on_loaded(données)` sur le thread GTK, ou `on_load_failed(erreur)` :
///    une erreur de lecture met le panneau en `Degraded`, **jamais** dans un état vide (§4.3) ;
/// 3. l'utilisateur modifie l'état via les cas d'usage du panneau ;
/// 4. `validate()` puis `contribution()` au moment d'appliquer ;
/// 5. après un succès, retour en 1 (rechargement).
pub trait PanelBackend {
    /// Descripteur statique du panneau.
    fn descriptor(&self) -> &'static PanelDescriptor;

    /// Tâche de lecture, exécutée hors du thread GTK.
    fn load_job(&self) -> LoadJob;

    /// Intègre le résultat de la lecture sur le thread GTK : état courant,
    /// disponibilité, prérequis. Une erreur renvoyée ici (données incohérentes)
    /// est traitée comme [`on_load_failed`](PanelBackend::on_load_failed).
    fn on_loaded(&mut self, loaded: Loaded) -> Result<(), PanelError>;

    /// La tâche de lecture a échoué (ou `on_loaded` a renvoyé une erreur) :
    /// le panneau passe en `Degraded` avec l'erreur et le chemin du fichier,
    /// **sans jamais se remettre dans un état vide** (§4.3, §5.8). Il refuse
    /// ensuite de produire une contribution jusqu'au prochain chargement réussi.
    ///
    /// Ajout au croquis de §4.3 : sans elle, la fenêtre ne pourrait pas
    /// remettre au backend l'erreur d'une [`LoadJob`].
    fn on_load_failed(&mut self, error: PanelError);

    /// Disponibilité courante : `Available`, `Hidden(raison)` ou
    /// `Degraded(problèmes)`.
    fn availability(&self) -> Availability;

    /// Prérequis manquants et avertissements, calculés au chargement.
    fn health(&self) -> Vec<Issue>;

    /// Vrai si des modifications différées attendent d'être appliquées
    /// (pastille de la barre latérale, barre d'attente, §3.3).
    fn has_pending_changes(&self) -> bool;

    /// Résumé lisible des modifications en attente (bouton « Voir »).
    fn pending_summary(&self) -> Vec<ChangeDescription>;

    /// Validation des modifications en attente ; une erreur bloque
    /// l'application et renvoie au panneau (§3.3).
    fn validate(&self) -> Result<(), Vec<ValidationError>>;

    /// Ce que le panneau demande d'appliquer (§4.4). Refuse
    /// ([`PanelError::Degraded`]) tant que la lecture n'a pas réussi.
    fn contribution(&self) -> Result<Contribution, PanelError>;

    /// Revient exactement à l'état chargé, sans E/S.
    fn discard(&mut self);

    /// Recharge l'état lu en gardant les modifications en attente qui ne sont
    /// pas en conflit (§5.9). Renvoie `Ok(true)` si elles ont été gardées,
    /// `Ok(false)` si le panneau ne sait pas le faire : l'état n'a alors PAS
    /// été modifié, et la fenêtre garde son comportement actuel (empreinte
    /// périmée, puis « Recharger les panneaux »).
    ///
    /// Par défaut : recharge seulement s'il n'y a rien en attente. Les
    /// panneaux qui savent faire mieux la redéfinissent.
    fn rebase(&mut self, loaded: Loaded) -> Result<bool, PanelError> {
        if self.has_pending_changes() {
            Ok(false)
        } else {
            self.on_loaded(loaded).map(|()| true)
        }
    }

    /// Reprises d'anciens formats détectées au chargement (§4.6, §4.7).
    fn migrations(&self) -> Vec<Box<dyn Migration>> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_downcast() {
        let loaded = Loaded::new(42_u32);
        assert_eq!(loaded.downcast::<u32>().unwrap(), 42);
        let loaded = Loaded::new("x".to_owned());
        assert_eq!(
            loaded.downcast::<u32>().unwrap_err(),
            PanelError::UnexpectedLoaded
        );
    }
}
