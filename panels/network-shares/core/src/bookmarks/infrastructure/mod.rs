//! Infrastructure de la fonctionnalité `bookmarks` : applique les
//! opérations par le port `DesktopEnv` (GTK ou KDE selon la session).

use glfos_core::contract::DesktopEnv;

use super::domain::UserOp;

/// Applique les opérations ; renvoie un message par échec (un échec ne
/// bloque pas les suivantes : la configuration est déjà appliquée).
pub fn apply(desktop: &dyn DesktopEnv, ops: &[UserOp]) -> Vec<String> {
    let mut failures = Vec::new();
    for op in ops {
        let result = match op {
            UserOp::AddBookmark { uri, label } => desktop.add_bookmark(uri, label),
            UserOp::RemoveBookmark { uri } => desktop.remove_bookmark(uri),
            UserOp::AddShortcut { name, uri } => desktop.add_desktop_shortcut(name, uri),
            UserOp::RemoveShortcut { name } => desktop.remove_desktop_shortcut(name),
        };
        if let Err(e) = result {
            failures.push(e.to_string());
        }
    }
    failures
}
