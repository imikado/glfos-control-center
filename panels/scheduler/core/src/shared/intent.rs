//! Changement demandé à l'ordonnanceur, et ce qu'il implique pour le choix de
//! démarrage : comme glf-scx, un choix de démarrage enregistré suit ce que
//! l'utilisateur lance (ou disparaît s'il arrête l'ordonnanceur).

use super::{BootChoice, Mode};

/// Changement demandé par l'utilisateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    /// Lance cet ordonnanceur dans ce mode (remplace celui qui tourne).
    Apply {
        /// Ordonnanceur.
        sched: String,
        /// Mode.
        mode: Mode,
    },
    /// Arrête l'ordonnanceur.
    Stop,
}

/// Mise à jour du choix de démarrage qui suit un changement réussi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootSync {
    /// Enregistrer ce choix.
    Set(BootChoice),
    /// Revenir au défaut.
    Clear,
}

/// Décide s'il faut mettre le choix de démarrage au pas. Rien n'est fait si
/// aucun choix n'est enregistré, ou s'il est déjà identique.
pub fn boot_sync(saved: Option<&BootChoice>, intent: &Intent) -> Option<BootSync> {
    let saved = saved?;
    match intent {
        Intent::Stop => Some(BootSync::Clear),
        Intent::Apply { sched, mode } => {
            if saved.sched == *sched && saved.mode == *mode {
                None
            } else {
                Some(BootSync::Set(BootChoice {
                    sched: sched.clone(),
                    mode: *mode,
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(sched: &str, mode: Mode) -> BootChoice {
        BootChoice {
            sched: sched.into(),
            mode,
        }
    }

    #[test]
    fn nothing_saved_nothing_to_sync() {
        let apply = Intent::Apply {
            sched: "scx_lavd".into(),
            mode: Mode::Gaming,
        };
        assert_eq!(boot_sync(None, &apply), None);
        assert_eq!(boot_sync(None, &Intent::Stop), None);
    }

    #[test]
    fn saved_choice_follows_the_change() {
        let saved = choice("scx_lavd", Mode::Gaming);
        assert_eq!(
            boot_sync(Some(&saved), &Intent::Stop),
            Some(BootSync::Clear)
        );
        let same = Intent::Apply {
            sched: "scx_lavd".into(),
            mode: Mode::Gaming,
        };
        assert_eq!(boot_sync(Some(&saved), &same), None);
        let other = Intent::Apply {
            sched: "scx_lavd".into(),
            mode: Mode::Auto,
        };
        assert_eq!(
            boot_sync(Some(&saved), &other),
            Some(BootSync::Set(choice("scx_lavd", Mode::Auto)))
        );
    }
}
