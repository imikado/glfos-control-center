//! Partagé entre les fonctionnalités `live` et `boot` (§4.8) : la liste
//! fermée des ordonnanceurs proposés et les modes de `scx_loader`. Ce
//! domaine vient de `lib.rs` de glf-scx ; le helper le réutilise pour valider
//! les actions root (même liste, mêmes numéros).

/// Ordonnanceur choisi quand rien ne tourne et qu'aucun choix de démarrage
/// n'est enregistré.
pub const DEFAULT_SCHED: &str = "scx_lavd";

/// Ordonnanceurs proposés, dans l'ordre d'affichage. Tous sont livrés par
/// `scx.rustscheds` et connus de `scx_loader`.
pub const SCHEDULERS: &[&str] = &[
    "scx_lavd",
    "scx_bpfland",
    "scx_cosmos",
    "scx_p2dq",
    "scx_flash",
    "scx_rusty",
];

/// Vrai si l'ordonnanceur est dans la liste fermée.
pub fn is_offered(sched: &str) -> bool {
    SCHEDULERS.contains(&sched)
}

/// Modes de `scx_loader`, avec leurs numéros sur D-Bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Réglages par défaut de l'ordonnanceur.
    Auto = 0,
    /// Jeu.
    Gaming = 1,
    /// Économie d'énergie.
    PowerSave = 2,
    /// Faible latence.
    LowLatency = 3,
    /// Serveur (existe côté `scx_loader`, non proposé en carte).
    Server = 4,
}

impl Mode {
    /// Tous les modes, par numéro.
    pub const ALL: [Mode; 5] = [
        Mode::Auto,
        Mode::Gaming,
        Mode::PowerSave,
        Mode::LowLatency,
        Mode::Server,
    ];

    /// Modes proposés en cartes, dans l'ordre d'affichage.
    pub const CARDS: [Mode; 4] = [Mode::Gaming, Mode::LowLatency, Mode::PowerSave, Mode::Auto];

    /// Mode portant ce numéro D-Bus.
    pub fn from_u32(value: u32) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| *m as u32 == value)
    }

    /// Nom utilisé dans les actions du helper (ancienne ligne de commande).
    pub fn cli_name(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Gaming => "gaming",
            Mode::PowerSave => "powersave",
            Mode::LowLatency => "lowlatency",
            Mode::Server => "server",
        }
    }

    /// Mode portant ce nom de ligne de commande.
    pub fn from_cli_name(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.cli_name() == name)
    }

    /// Nom utilisé dans le TOML de `scx_loader`.
    pub fn toml_name(self) -> &'static str {
        match self {
            Mode::Auto => "Auto",
            Mode::Gaming => "Gaming",
            Mode::PowerSave => "PowerSave",
            Mode::LowLatency => "LowLatency",
            Mode::Server => "Server",
        }
    }

    /// Mode portant ce nom TOML.
    pub fn from_toml_name(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.toml_name() == name)
    }
}

pub mod boot_file;
pub mod intent;

pub use boot_file::{BootChoice, BOOT_FILE};
pub use intent::{boot_sync, BootSync, Intent};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_match_scx_loader_numbers() {
        assert_eq!(Mode::from_u32(1), Some(Mode::Gaming));
        assert_eq!(Mode::from_u32(3), Some(Mode::LowLatency));
        assert_eq!(Mode::from_u32(9), None);
        for mode in Mode::ALL {
            assert_eq!(Mode::from_u32(mode as u32), Some(mode));
            assert_eq!(Mode::from_cli_name(mode.cli_name()), Some(mode));
            assert_eq!(Mode::from_toml_name(mode.toml_name()), Some(mode));
        }
    }

    #[test]
    fn scheduler_list_is_closed() {
        assert!(is_offered("scx_lavd"));
        assert!(!is_offered("SCX_LAVD"));
        assert!(!is_offered("scx_evil"));
        assert!(is_offered(DEFAULT_SCHED));
    }
}
