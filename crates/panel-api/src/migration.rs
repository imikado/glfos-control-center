//! Reprise des anciens formats (spec §4.6 « Migration », §4.7 « Évolution des formats »).

use crate::contribution::FileOp;
use crate::error::PanelError;

/// Élément d'une migration, listé dans le résumé avant application (§4.6,
/// point 5). Un élément `optional` peut être décoché par l'utilisateur (ex.
/// chaque bloc `fileSystems` de `hardware-configuration.nix`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationItem {
    /// Identifiant stable dans la migration (ex. `fileSystems."/data"`).
    pub id: String,
    /// Description lisible, déjà traduite.
    pub description: String,
    /// Vrai si l'utilisateur peut exclure cet élément.
    pub optional: bool,
}

/// Une migration de format, détectée au chargement par le panneau.
///
/// La reprise des fichiers des anciennes applications est la migration
/// « version 0 » de chaque panneau (§4.7). Le pipeline commun l'exécute dans
/// la transaction du helper, la liste dans le résumé et la rend réversible.
///
/// Les données nécessaires (anciens fichiers lus, empreintes) sont capturées
/// par la [`LoadJob`](crate::LoadJob) : les méthodes ci-dessous sont **pures**.
pub trait Migration {
    /// Identifiant stable (ex. `firewall-v0-nfm`).
    fn id(&self) -> &'static str;

    /// Version de départ (`0` : ancienne application).
    fn source_version(&self) -> u32;

    /// Version d'arrivée (`data_version` du panneau).
    fn target_version(&self) -> u32;

    /// Description lisible de la migration, déjà traduite.
    fn describe(&self) -> String;

    /// Ligne du résumé « Voir » décrivant la migration : gabarit traduisible
    /// (`ChangeDescription::templated`). Par défaut, [`Self::describe`] tel quel.
    fn change(&self) -> crate::ChangeDescription {
        crate::ChangeDescription::new(crate::ChangeKind::Migration, self.describe())
    }

    /// Éléments migrés, pour le résumé.
    fn items(&self) -> Vec<MigrationItem>;

    /// Opérations à appliquer, sans les éléments facultatifs exclus par
    /// l'utilisateur. **Idempotente** : sur un système déjà migré, elle ne
    /// renvoie aucune opération. Une lecture impossible donne une erreur,
    /// jamais une reprise sur une configuration vide (§4.5).
    fn operations(&self, excluded: &[String]) -> Result<Vec<FileOp>, PanelError>;
}
