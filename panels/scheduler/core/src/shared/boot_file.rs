//! Fichier de démarrage `/var/lib/glf-scx/config.toml`, lu par `scx_loader`
//! (via `/etc/scx_loader/config.toml`) : même chemin et même format que
//! glf-scx (question ouverte 5 : on garde le chemin).

use super::{is_offered, Mode};

/// Chemin système du fichier de démarrage.
pub const BOOT_FILE: &str = "/var/lib/glf-scx/config.toml";

/// Ordonnanceur et mode relancés au démarrage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootChoice {
    /// Ordonnanceur (dans la liste fermée).
    pub sched: String,
    /// Mode.
    pub mode: Mode,
}

impl BootChoice {
    /// Contenu du fichier : octet pour octet celui de glf-scx.
    pub fn to_toml(&self) -> String {
        format!(
            "# Managed by GLF-scx: scheduler started at boot.\n\
             default_sched = \"{}\"\n\
             default_mode = \"{}\"\n",
            self.sched,
            self.mode.toml_name()
        )
    }

    /// Relit ce que `to_toml` a écrit. Tout autre contenu (autre format,
    /// ordonnanceur hors liste, fichier vide) donne `None`.
    pub fn parse(content: &str) -> Option<BootChoice> {
        let mut sched = None;
        let mut mode = None;
        for line in content.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"');
            match key.trim() {
                "default_sched" => sched = Some(value.to_owned()),
                "default_mode" => mode = Mode::from_toml_name(value),
                _ => {}
            }
        }
        Some(BootChoice {
            sched: sched.filter(|s| is_offered(s))?,
            mode: mode.unwrap_or(Mode::Auto),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_choice_round_trip() {
        let choice = BootChoice {
            sched: "scx_lavd".into(),
            mode: Mode::Gaming,
        };
        assert_eq!(BootChoice::parse(&choice.to_toml()), Some(choice));
    }

    #[test]
    fn boot_choice_rejects_unknown_scheduler() {
        assert_eq!(BootChoice::parse("default_sched = \"scx_evil\"\n"), None);
        assert_eq!(BootChoice::parse(""), None);
    }

    #[test]
    fn written_format_is_exact() {
        let choice = BootChoice {
            sched: "scx_bpfland".into(),
            mode: Mode::PowerSave,
        };
        assert_eq!(
            choice.to_toml(),
            "# Managed by GLF-scx: scheduler started at boot.\ndefault_sched = \"scx_bpfland\"\ndefault_mode = \"PowerSave\"\n"
        );
    }

    #[test]
    fn unknown_mode_falls_back_to_auto() {
        let choice = BootChoice::parse("default_sched = \"scx_rusty\"\ndefault_mode = \"auto\"\n");
        assert_eq!(choice.map(|c| c.mode), Some(Mode::Auto));
    }
}
