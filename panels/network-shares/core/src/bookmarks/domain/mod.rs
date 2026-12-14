//! Domaine de la fonctionnalité `bookmarks` : signets du gestionnaire de
//! fichiers (GTK ou KDE) et raccourcis bureau des partages distants.
//! **Sans E/S.** Côté utilisateur (§5.7) : fait après une application
//! réussie, jamais en root. Remplace la réécriture de la liste entière de
//! signets de nix-samba (qui retirait toute ligne contenant un chemin
//! supprimé) par des opérations ciblées.

/// Un partage vu par les signets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Point de montage.
    pub mount_path: String,
    /// Nom du signet.
    pub label: String,
    /// Raccourci sur le bureau.
    pub desktop: bool,
}

/// Opération à faire dans la session de l'utilisateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserOp {
    /// Ajoute (ou remplace) le signet.
    AddBookmark {
        /// `file:///point/de/montage`.
        uri: String,
        /// Nom affiché.
        label: String,
    },
    /// Retire le signet.
    RemoveBookmark {
        /// `file:///point/de/montage`.
        uri: String,
    },
    /// Crée le raccourci bureau.
    AddShortcut {
        /// Nom du raccourci.
        name: String,
        /// `file:///point/de/montage`.
        uri: String,
    },
    /// Retire le raccourci bureau.
    RemoveShortcut {
        /// Nom du raccourci.
        name: String,
    },
}

/// URI d'un point de montage.
pub fn uri_of(mount_path: &str) -> String {
    format!("file://{mount_path}")
}

/// Opérations qui font passer les signets de `before` à `after`. Idempotent :
/// un état inchangé ne donne rien.
pub fn plan(before: &[Entry], after: &[Entry]) -> Vec<UserOp> {
    let mut ops = Vec::new();
    for old in before {
        let kept = after.iter().find(|a| a.mount_path == old.mount_path);
        if kept.is_none() {
            ops.push(UserOp::RemoveBookmark {
                uri: uri_of(&old.mount_path),
            });
        }
        if old.desktop && kept.is_none_or(|k| !k.desktop || k.label != old.label) {
            ops.push(UserOp::RemoveShortcut {
                name: old.label.clone(),
            });
        }
    }
    for new in after {
        let old = before.iter().find(|b| b.mount_path == new.mount_path);
        let uri = uri_of(&new.mount_path);
        if old.is_none_or(|o| o.label != new.label) {
            ops.push(UserOp::AddBookmark {
                uri: uri.clone(),
                label: new.label.clone(),
            });
        }
        if new.desktop && old.is_none_or(|o| !o.desktop || o.label != new.label) {
            ops.push(UserOp::AddShortcut {
                name: new.label.clone(),
                uri,
            });
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(path: &str, label: &str, desktop: bool) -> Entry {
        Entry {
            mount_path: path.into(),
            label: label.into(),
            desktop,
        }
    }

    #[test]
    fn nothing_changed_nothing_to_do() {
        let a = [e("/media/a", "A", true)];
        assert!(plan(&a, &a).is_empty());
    }

    #[test]
    fn added_removed_and_renamed() {
        let before = [e("/media/a", "A", true), e("/media/b", "B", false)];
        let after = [e("/media/b", "Bee", false), e("/media/c", "C", true)];
        let ops = plan(&before, &after);
        assert!(ops.contains(&UserOp::RemoveBookmark {
            uri: "file:///media/a".into()
        }));
        assert!(ops.contains(&UserOp::RemoveShortcut { name: "A".into() }));
        assert!(ops.contains(&UserOp::AddBookmark {
            uri: "file:///media/b".into(),
            label: "Bee".into()
        }));
        assert!(ops.contains(&UserOp::AddShortcut {
            name: "C".into(),
            uri: "file:///media/c".into()
        }));
        assert_eq!(ops.len(), 5);
    }

    #[test]
    fn toggling_the_desktop_shortcut() {
        let on = [e("/m", "M", true)];
        let off = [e("/m", "M", false)];
        assert_eq!(
            plan(&on, &off),
            vec![UserOp::RemoveShortcut { name: "M".into() }]
        );
        assert_eq!(
            plan(&off, &on),
            vec![UserOp::AddShortcut {
                name: "M".into(),
                uri: "file:///m".into()
            }]
        );
    }
}
