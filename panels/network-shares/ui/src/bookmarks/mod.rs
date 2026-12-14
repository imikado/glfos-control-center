//! Page de la fonctionnalité `bookmarks` (§4.8) : explication. Les signets
//! (GTK ou KDE) et raccourcis bureau se règlent dans la page d'un partage
//! distant (nom du signet, « Show on desktop ») et sont faits après une
//! application réussie, jamais en root (§5.7).

use adw::prelude::*;
use gettextrs::gettext;

use crate::FeatureGroup;

/// Groupe d'information.
pub(crate) fn group() -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Bookmarks"))
        .build();
    group.add(
        &adw::ActionRow::builder()
            .title(gettext("File manager bookmarks"))
            .subtitle(gettext(
                "Each remote share gets a bookmark in your file manager once the changes are applied; the option \"Show on desktop\" also adds a shortcut",
            ))
            .subtitle_lines(0)
            .build(),
    );
    Box::new(BookmarksGroup { group })
}

struct BookmarksGroup {
    group: adw::PreferencesGroup,
}

impl FeatureGroup for BookmarksGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {}
}
