//! Page de la fonctionnalité `discovery` (§4.8) : explication. La recherche
//! elle-même est un dialogue ouvert depuis l'adresse d'un partage distant
//! (`shared::pick`) ; les tâches (mDNS, `smbclient -L`) tournent hors du thread GTK.

use adw::prelude::*;
use gettextrs::gettext;

use crate::FeatureGroup;

/// Groupe d'information.
pub(crate) fn group() -> Box<dyn FeatureGroup> {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Network discovery"))
        .build();
    group.add(
        &adw::ActionRow::builder()
            .title(gettext("Find a server"))
            .subtitle(gettext(
                "When adding a remote share, use the network button next to the address to list the servers and their shares",
            ))
            .subtitle_lines(0)
            .build(),
    );
    Box::new(DiscoveryGroup { group })
}

struct DiscoveryGroup {
    group: adw::PreferencesGroup,
}

impl FeatureGroup for DiscoveryGroup {
    fn widgets(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.group.clone()]
    }

    fn refresh(&self) {}
}
