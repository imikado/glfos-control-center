use std::path::PathBuf;

use super::PortError;

/// Compte système (`/etc/passwd`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserAccount {
    /// Nom de connexion.
    pub name: String,
    /// UID.
    pub uid: u32,
    /// GID du groupe principal.
    pub gid: u32,
    /// Champ GECOS (nom complet).
    pub gecos: String,
    /// Dossier personnel.
    pub home: PathBuf,
    /// Shell.
    pub shell: PathBuf,
}

impl UserAccount {
    /// Compte humain : UID entre 1000 et 59999 (convention NixOS), hors `nobody`.
    pub fn is_human(&self) -> bool {
        (1000..60000).contains(&self.uid) && self.name != "nobody"
    }
}

/// Groupe système (`/etc/group`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserGroup {
    /// Nom du groupe.
    pub name: String,
    /// GID.
    pub gid: u32,
    /// Membres secondaires.
    pub members: Vec<String>,
}

/// Utilisateurs et groupes du système (spec §2.3, §6.3, §6.5).
pub trait SystemUsers: Send + Sync {
    /// Tous les comptes.
    fn users(&self) -> Result<Vec<UserAccount>, PortError>;

    /// Tous les groupes.
    fn groups(&self) -> Result<Vec<UserGroup>, PortError>;

    /// Compte qui exécute l'interface.
    fn current_user(&self) -> Result<UserAccount, PortError>;
}
