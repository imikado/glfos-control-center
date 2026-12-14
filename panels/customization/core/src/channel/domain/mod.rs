//! Domaine de la fonctionnalité `channel` : canal GLF OS (`main` ou
//! `testing`), porté par les inputs `glf.url` et `glf-channels.url` de
//! `flake.nix`. Sans E/S. Un changement de canal suit la logique du bureau :
//! reconstruction `boot`.

use std::str::FromStr;

use glfos_nix::flake::Channel;
use glfos_panel_api::ValidationError;

/// Canal chargé et canal choisi.
#[derive(Debug, Clone, Default)]
pub struct ChannelChoice {
    /// Canal reconnu dans `flake.nix` ; `None` : pointe ailleurs ou illisible.
    loaded: Option<String>,
    current: Option<String>,
    /// Le schéma du flake est connu : on peut le modifier.
    supported: bool,
}

impl ChannelChoice {
    /// Charge le canal du flake.
    pub fn load(&mut self, channel: Option<String>, supported: bool) {
        self.loaded = channel.clone();
        self.current = channel;
        self.supported = supported;
    }

    /// Oublie tout.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    /// Canaux proposés.
    pub fn names(&self) -> Vec<&'static str> {
        Channel::ALL.iter().map(|c| c.as_str()).collect()
    }

    /// Le canal peut être changé.
    pub fn available(&self) -> bool {
        self.supported
    }

    /// Canal choisi.
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// Canal lu au chargement.
    pub fn loaded(&self) -> Option<&str> {
        self.loaded.as_deref()
    }

    /// Choisit un canal connu ; faux s'il est inconnu ou si le flake n'est
    /// pas modifiable.
    pub fn select(&mut self, channel: &str) -> bool {
        if !self.supported || Channel::from_str(channel).is_err() {
            return false;
        }
        self.current = Some(channel.to_owned());
        true
    }

    /// Revient au canal chargé.
    pub fn reset(&mut self) {
        self.current = self.loaded.clone();
    }

    /// Le canal a changé depuis le chargement.
    pub fn changed(&self) -> bool {
        self.current != self.loaded
    }

    /// Canal à écrire, s'il a changé.
    pub fn target(&self) -> Option<Channel> {
        if self.changed() {
            self.current
                .as_deref()
                .and_then(|c| Channel::from_str(c).ok())
        } else {
            None
        }
    }

    /// Un canal à écrire sur un flake non modifiable est refusé.
    pub fn validate(&self) -> Vec<ValidationError> {
        if self.changed() && !self.supported {
            return vec![ValidationError::new(
                "The channel cannot be changed: flake.nix has an unknown schema",
            )
            .at("channel", "channel")];
        }
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_channels_on_a_supported_flake() {
        let mut c = ChannelChoice::default();
        c.load(Some("main".into()), true);
        assert!(c.available() && !c.changed() && c.target().is_none());
        assert!(!c.select("nightly"));
        assert!(c.select("testing") && c.changed());
        assert_eq!(c.target(), Some(Channel::Testing));
        c.reset();
        assert_eq!(c.current(), Some("main"));

        let mut old = ChannelChoice::default();
        old.load(Some("main".into()), false);
        assert!(!old.select("testing") && !old.available());
        assert_eq!(old.names(), ["main", "testing"]);
    }
}
