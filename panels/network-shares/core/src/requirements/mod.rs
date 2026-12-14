//! Fonctionnalité `requirements` du panneau `network-shares` (§4.8) :
//! vérification et correction des prérequis du client CIFS (`cifs-utils`,
//! wrapper `mount.cifs`). La correction est l'écriture de `samba.nix`, qui
//! les contient toujours.

pub mod domain;
pub mod infrastructure;

use domain::Missing;

/// État de la fonctionnalité : ce qui manquait au dernier `samba.nix` lu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requirements {
    missing: Vec<Missing>,
}

impl Requirements {
    /// Examine le `samba.nix` lu (`None` : absent ; illisible : rien à dire
    /// ici, le panneau est alors dégradé ailleurs).
    pub fn observe(&mut self, client_text: Option<&str>) {
        self.missing = match client_text {
            None => Vec::new(),
            Some(text) => domain::missing(text).unwrap_or_default(),
        };
    }

    /// Oublie l'observation.
    pub fn unload(&mut self) {
        self.missing.clear();
    }

    /// Prérequis manquants.
    pub fn missing(&self) -> &[Missing] {
        &self.missing
    }
}
