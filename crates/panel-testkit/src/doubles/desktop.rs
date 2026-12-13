//! Bureau factice ([`FakeDesktop`]) : signets et raccourcis en mémoire.

use std::collections::BTreeMap;
use std::sync::Mutex;

use glfos_core::contract::{Desktop, DesktopEnv, PortError};

use crate::calls::{lock, CallLog};

/// Un appel reçu par [`FakeDesktop`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopCall {
    /// `add_bookmark(uri, label)`.
    AddBookmark(String, String),
    /// `remove_bookmark(uri)`.
    RemoveBookmark(String),
    /// `add_desktop_shortcut(name, uri)`.
    AddShortcut(String, String),
    /// `remove_desktop_shortcut(name)`.
    RemoveShortcut(String),
}

#[derive(Debug, Default)]
struct State {
    bookmarks: BTreeMap<String, String>,
    shortcuts: BTreeMap<String, String>,
    failure: Option<PortError>,
}

/// [`DesktopEnv`] en mémoire : les opérations sont idempotentes, comme
/// l'adaptateur réel. Bureau GNOME par défaut.
#[derive(Debug)]
pub struct FakeDesktop {
    desktop: Desktop,
    state: Mutex<State>,
    calls: CallLog<DesktopCall>,
}

impl Default for FakeDesktop {
    fn default() -> Self {
        FakeDesktop::new(Desktop::Gnome)
    }
}

impl FakeDesktop {
    /// Bureau donné, sans signet ni raccourci.
    pub fn new(desktop: Desktop) -> Self {
        FakeDesktop {
            desktop,
            state: Mutex::new(State::default()),
            calls: CallLog::new(),
        }
    }

    /// Journal des appels.
    pub fn calls(&self) -> &CallLog<DesktopCall> {
        &self.calls
    }

    /// Signets présents (`uri` → libellé).
    pub fn bookmarks(&self) -> BTreeMap<String, String> {
        lock(&self.state).bookmarks.clone()
    }

    /// Raccourcis présents (`nom` → `uri`).
    pub fn shortcuts(&self) -> BTreeMap<String, String> {
        lock(&self.state).shortcuts.clone()
    }

    /// Toute modification échoue avec `error`.
    pub fn fail(&self, error: PortError) -> &Self {
        lock(&self.state).failure = Some(error);
        self
    }

    fn mutate(&self, call: DesktopCall) -> Result<(), PortError> {
        self.calls.record(call.clone());
        let mut state = lock(&self.state);
        if let Some(e) = &state.failure {
            return Err(e.clone());
        }
        match call {
            DesktopCall::AddBookmark(uri, label) => {
                state.bookmarks.insert(uri, label);
            }
            DesktopCall::RemoveBookmark(uri) => {
                state.bookmarks.remove(&uri);
            }
            DesktopCall::AddShortcut(name, uri) => {
                state.shortcuts.insert(name, uri);
            }
            DesktopCall::RemoveShortcut(name) => {
                state.shortcuts.remove(&name);
            }
        }
        Ok(())
    }
}

impl DesktopEnv for FakeDesktop {
    fn desktop(&self) -> Desktop {
        self.desktop.clone()
    }

    fn add_bookmark(&self, uri: &str, label: &str) -> Result<(), PortError> {
        self.mutate(DesktopCall::AddBookmark(uri.to_owned(), label.to_owned()))
    }

    fn remove_bookmark(&self, uri: &str) -> Result<(), PortError> {
        self.mutate(DesktopCall::RemoveBookmark(uri.to_owned()))
    }

    fn add_desktop_shortcut(&self, name: &str, uri: &str) -> Result<(), PortError> {
        self.mutate(DesktopCall::AddShortcut(name.to_owned(), uri.to_owned()))
    }

    fn remove_desktop_shortcut(&self, name: &str) -> Result<(), PortError> {
        self.mutate(DesktopCall::RemoveShortcut(name.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idempotent_bookmarks_and_shortcuts() {
        let d = FakeDesktop::new(Desktop::Plasma);
        assert_eq!(d.desktop(), Desktop::Plasma);
        d.add_bookmark("file:///mnt/nas", "NAS").unwrap();
        d.add_bookmark("file:///mnt/nas", "NAS").unwrap();
        assert_eq!(d.bookmarks().len(), 1);
        d.remove_bookmark("file:///mnt/nas").unwrap();
        d.remove_bookmark("file:///mnt/nas").unwrap();
        assert!(d.bookmarks().is_empty());
        d.add_desktop_shortcut("NAS", "file:///mnt/nas").unwrap();
        assert_eq!(d.shortcuts()["NAS"], "file:///mnt/nas");
        d.remove_desktop_shortcut("NAS").unwrap();
        assert!(d.shortcuts().is_empty());
        assert_eq!(d.calls().len(), 6);
        d.fail(PortError::Other("read-only home".into()));
        assert!(d.add_bookmark("file:///x", "x").is_err());
        assert!(d.bookmarks().is_empty());
    }
}
