//! Actions root d'un panneau, exécutées par le helper (spec §4.3, §4.4, §5.2, §5.6).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::{ActionError, Refusal};
use crate::event::EventSink;
use crate::secret::SecretStore;

/// Moment d'exécution d'une action root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Phase {
    /// Avant la reconstruction, dans la transaction du helper.
    BeforeRebuild,
    /// Après une reconstruction réussie (ex. mot de passe Samba) ; un échec
    /// est un avertissement ciblé, la configuration n'est pas annulée (§5.8).
    AfterRebuild,
    /// Action immédiate, hors reconstruction (formatage, ordonnanceur au
    /// démarrage, §5.6) : sous-commande dédiée du helper.
    Immediate,
}

/// Actions root propres à un panneau (spec §4.3). Le helper reste **fermé** :
/// il n'exécute que le code des handlers compilés avec lui (§4.4).
///
/// Un panneau sans action root (cas le plus courant) n'en fournit pas.
pub trait PrivilegedHandler: Send + Sync {
    /// Identifiant du panneau (= `PanelDescriptor::id`).
    fn panel_id(&self) -> &'static str;

    /// Désérialise **et** valide l'action : tout ce qui n'est pas reconnu est
    /// refusé (champ inconnu, valeur hors liste fermée, secret absent…). Le
    /// helper ne fait pas confiance à l'interface (§5.2).
    fn parse(
        &self,
        action: &serde_json::Value,
        secrets: &SecretStore,
    ) -> Result<Box<dyn PrivilegedAction>, Refusal>;
}

/// Action root validée, prête à être exécutée. Toutes les actions sont
/// **idempotentes** : les relancer ne produit pas de double effet (§5.8).
pub trait PrivilegedAction {
    /// Ligne du journal décrivant l'action (sans secret).
    fn describe(&self) -> String;

    /// Moment d'exécution.
    fn phase(&self) -> Phase;

    /// Exécute l'action via les seules opérations de [`RootSystem`].
    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError>;
}

/// Sortie d'un programme lancé par [`RootSystem::run`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandOutput {
    /// Code de sortie (`None` : tué par un signal).
    pub status: Option<i32>,
    /// Sortie standard.
    pub stdout: Vec<u8>,
    /// Sortie d'erreur.
    pub stderr: Vec<u8>,
}

impl CommandOutput {
    /// Vrai si le programme a renvoyé `0`.
    pub fn success(&self) -> bool {
        self.status == Some(0)
    }
}

/// Opérations root offertes aux actions des panneaux, implémentées par le
/// helper (spec §5.2, §8.1).
///
/// Les chemins sont des chemins **système** absolus (`/var/lib/glf-scx/config.toml`) ;
/// le helper les déplace sous `GLFOS_CC_ROOT` dans un binaire de test (§8.3),
/// refuse de suivre un lien symbolique (`O_NOFOLLOW`, `openat`) et écrit de
/// façon atomique. En `--dry-run`, les écritures et les commandes sont
/// décrites dans le journal sans être faites.
pub trait RootSystem {
    /// Vrai en mode `--dry-run` (rien n'est écrit ni lancé).
    fn dry_run(&self) -> bool;

    /// Lit un fichier (`None` s'il n'existe pas).
    fn read_file(&self, path: &Path) -> Result<Option<Vec<u8>>, ActionError>;

    /// Écrit un fichier de façon atomique (fichier temporaire dans le même
    /// dossier, `fsync`, `rename`, `fsync` du dossier) avec les droits `mode`
    /// et, si donné, le propriétaire `(uid, gid)`.
    fn write_file(
        &self,
        path: &Path,
        contents: &[u8],
        mode: u32,
        owner: Option<(u32, u32)>,
    ) -> Result<(), ActionError>;

    /// Supprime un fichier ; pas d'erreur s'il n'existe pas (idempotence).
    fn remove_file(&self, path: &Path) -> Result<(), ActionError>;

    /// Crée un dossier et ses parents avec les droits `mode`.
    fn create_dir_all(&self, path: &Path, mode: u32) -> Result<(), ActionError>;

    /// Lance un programme par son **chemin absolu dans le store Nix, fixé à la
    /// compilation** (§8.1), jamais via `PATH` ni `sh -c`. `stdin` sert à
    /// transmettre un secret sans le mettre en argument.
    fn run(
        &self,
        program: &Path,
        args: &[OsString],
        stdin: Option<&[u8]>,
    ) -> Result<CommandOutput, ActionError>;

    /// Chemin réel correspondant à un chemin système (identité hors bac à sable).
    fn resolve(&self, path: &Path) -> PathBuf;
}
