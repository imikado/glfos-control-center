use super::PortError;

/// Bureau de la session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Desktop {
    /// GNOME.
    Gnome,
    /// KDE Plasma.
    Plasma,
    /// Autre bureau (valeur de `XDG_CURRENT_DESKTOP`).
    Other(String),
    /// Inconnu.
    Unknown,
}

/// Intégration au bureau de l'utilisateur (spec §2.3, §5.7) : détection
/// GNOME/KDE, signets du gestionnaire de fichiers (GTK
/// `~/.config/gtk-3.0/bookmarks`, KDE `user-places.xbel`), raccourcis bureau.
///
/// S'exécute **côté utilisateur**, jamais en root, après une application réussie.
/// Toutes les opérations sont idempotentes.
pub trait DesktopEnv: Send + Sync {
    /// Bureau courant.
    fn desktop(&self) -> Desktop;

    /// Ajoute un signet (`uri`, ex. `file:///mnt/nas`, avec un libellé).
    fn add_bookmark(&self, uri: &str, label: &str) -> Result<(), PortError>;

    /// Retire un signet.
    fn remove_bookmark(&self, uri: &str) -> Result<(), PortError>;

    /// Crée un raccourci sur le bureau.
    fn add_desktop_shortcut(&self, name: &str, uri: &str) -> Result<(), PortError>;

    /// Retire un raccourci du bureau.
    fn remove_desktop_shortcut(&self, name: &str) -> Result<(), PortError>;
}
