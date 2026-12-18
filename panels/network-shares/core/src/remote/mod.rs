//! Fonctionnalité `remote` du panneau `network-shares` (§4.8) : partages
//! distants (client CIFS), liste, ajout, édition, suppression.
//!
//! - `domain/` : entités, validation, options de montage, **sans E/S** ;
//! - `infrastructure/` : écriture et lecture des `fileSystems` de `samba.nix`.
//!
//! Elle n'importe pas les internes d'une autre fonctionnalité : ce qui est
//! partagé dans le panneau va dans `shared/` (`cargo xtask check-architecture`).

pub mod domain;
pub mod infrastructure;

use glfos_panel_api::{ChangeDescription, ChangeKind, ValidationError};

use crate::shared::credentials_path_problem;
use domain::{RemoteSettings, RemoteShare};

/// Section de `settings.json` de la fonctionnalité.
pub const SECTION: &str = "remote";

/// État de la fonctionnalité : réglages chargés et réglages courants
/// (`None` tant que le panneau n'est pas chargé, ou s'il est en `Degraded`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Remote {
    loaded: Option<RemoteSettings>,
    current: Option<RemoteSettings>,
}

impl Remote {
    /// Réglages courants.
    pub fn settings(&self) -> Option<&RemoteSettings> {
        self.current.as_ref()
    }

    /// Partages courants.
    pub fn items(&self) -> &[RemoteShare] {
        self.current.as_ref().map_or(&[], |s| s.items.as_slice())
    }

    /// Partages tels que chargés (comparaison pour les signets).
    pub fn loaded_items(&self) -> &[RemoteShare] {
        self.loaded.as_ref().map_or(&[], |s| s.items.as_slice())
    }

    /// Cas d'usage : ajoute un partage (refusé si invalide ou en double).
    pub fn add(&mut self, share: RemoteShare) -> Result<usize, ValidationError> {
        let Some(current) = &mut self.current else {
            return Err(ValidationError::new("The panel is not loaded"));
        };
        domain::validate_against(&share, &current.items)?;
        current.items.push(share);
        Ok(current.items.len() - 1)
    }

    /// Cas d'usage : remplace le partage d'indice `index`.
    pub fn update(&mut self, index: usize, share: RemoteShare) -> Result<(), ValidationError> {
        let Some(current) = &mut self.current else {
            return Err(ValidationError::new("The panel is not loaded"));
        };
        if index >= current.items.len() {
            return Err(ValidationError::new("The share does not exist"));
        }
        let others: Vec<RemoteShare> = current
            .items
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, s)| s.clone())
            .collect();
        domain::validate_against(&share, &others)?;
        current.items[index] = share;
        Ok(())
    }

    /// Cas d'usage : supprime le partage d'indice `index`.
    pub fn remove(&mut self, index: usize) -> Option<RemoteShare> {
        let current = self.current.as_mut()?;
        (index < current.items.len()).then(|| current.items.remove(index))
    }

    /// Remplace les partages (reprise d'un `.nix` modifié à la main, migration).
    pub fn replace_loaded(&mut self, items: Vec<RemoteShare>) {
        let settings = RemoteSettings { items };
        self.loaded = Some(settings.clone());
        self.current = Some(settings);
    }

    /// Partages qui gardent un fichier d'identifiants sous `/etc/nixos`
    /// (fuite dans le store, §2.5) : à signaler, migration proposée.
    pub fn leaking_credentials(&self) -> Vec<&RemoteShare> {
        self.items()
            .iter()
            .filter(|s| {
                !s.credentials.is_empty() && credentials_path_problem(&s.credentials).is_some()
            })
            .collect()
    }
}

impl crate::Feature for Remote {
    fn name(&self) -> &'static str {
        SECTION
    }

    fn load(&mut self, section: Option<&serde_json::Value>) -> Result<(), String> {
        let settings = match section {
            None => RemoteSettings::default(),
            Some(value) => serde_json::from_value(value.clone()).map_err(|e| e.to_string())?,
        };
        self.loaded = Some(settings.clone());
        self.current = Some(settings);
        Ok(())
    }

    fn unload(&mut self) {
        *self = Self::default();
    }

    fn save(&self) -> Result<serde_json::Value, String> {
        let settings = self.current.clone().unwrap_or_default();
        serde_json::to_value(settings).map_err(|e| e.to_string())
    }

    fn has_pending_changes(&self) -> bool {
        self.current != self.loaded
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let (Some(loaded), Some(current)) = (&self.loaded, &self.current) else {
            return vec![];
        };
        let mut out = Vec::new();
        for share in &current.items {
            match loaded
                .items
                .iter()
                .find(|l| l.mount_path == share.mount_path)
            {
                None => out.push(
                    ChangeDescription::templated(
                        ChangeKind::Added,
                        "Remote share {0} ({1})",
                        [share.label.as_str(), share.mount_path.as_str()],
                    )
                    .in_feature(SECTION),
                ),
                Some(old) if old != share => out.push(
                    ChangeDescription::templated(
                        ChangeKind::Modified,
                        "Remote share {0} ({1})",
                        [share.label.as_str(), share.mount_path.as_str()],
                    )
                    .in_feature(SECTION),
                ),
                Some(_) => {}
            }
        }
        for old in &loaded.items {
            if !current.items.iter().any(|c| c.mount_path == old.mount_path) {
                out.push(
                    ChangeDescription::templated(
                        ChangeKind::Removed,
                        "Remote share {0} ({1})",
                        [old.label.as_str(), old.mount_path.as_str()],
                    )
                    .in_feature(SECTION),
                );
            }
        }
        out
    }

    fn validate(&self) -> Vec<ValidationError> {
        let Some(current) = &self.current else {
            return vec![];
        };
        let mut errors = Vec::new();
        for (index, share) in current.items.iter().enumerate() {
            let unchanged_credentials = self
                .loaded_items()
                .iter()
                .any(|l| l.mount_path == share.mount_path && l.credentials == share.credentials);
            for problem in domain::problems(share) {
                // Un chemin hérité de l'ancienne configuration reste accepté
                // tant qu'on n'y touche pas : il est signalé par `health()`.
                let legacy = unchanged_credentials
                    && credentials_path_problem(&share.credentials) == Some(problem);
                if !legacy {
                    errors.push(
                        ValidationError::new(format!("{}: {problem}", share.mount_path))
                            .at(SECTION, share.mount_path.clone()),
                    );
                }
            }
            if current.items[..index]
                .iter()
                .any(|o| o.mount_path == share.mount_path)
            {
                errors.push(
                    ValidationError::new(format!(
                        "{}: another share already uses this mount path",
                        share.mount_path
                    ))
                    .at(SECTION, share.mount_path.clone()),
                );
            }
        }
        errors
    }

    fn discard(&mut self) {
        self.current = self.loaded.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Feature;

    fn share(mount: &str) -> RemoteShare {
        RemoteShare::new(mount, "x", "//nas.example/data")
    }

    #[test]
    fn load_add_edit_remove_discard() {
        let mut feature = Remote::default();
        assert!(feature.add(share("/media/a")).is_err(), "not loaded");
        feature.load(None).unwrap();
        assert!(!feature.has_pending_changes());

        feature.add(share("/media/a")).unwrap();
        feature.add(share("/media/b")).unwrap();
        assert!(feature.add(share("/media/a")).is_err());
        assert_eq!(feature.pending_summary().len(), 2);
        feature.update(1, share("/media/c")).unwrap();
        assert!(feature.update(0, share("/media/c")).is_err());
        assert_eq!(
            feature.remove(0).map(|s| s.mount_path),
            Some("/media/a".into())
        );
        assert_eq!(feature.items().len(), 1);

        let saved = feature.save().unwrap();
        feature.discard();
        assert!(!feature.has_pending_changes());
        assert!(feature.items().is_empty());

        let mut reloaded = Remote::default();
        reloaded.load(Some(&saved)).unwrap();
        assert_eq!(reloaded.items().len(), 1);
        assert!(!reloaded.has_pending_changes());
        assert!(reloaded
            .load(Some(&serde_json::json!({ "unknown": 1 })))
            .is_err());
        reloaded.unload();
        assert!(reloaded.settings().is_none());
    }

    #[test]
    fn removal_and_edition_are_summarised() {
        let mut feature = Remote::default();
        feature
            .load(Some(
                &serde_json::json!({ "items": [share("/media/a"), share("/media/b")] }),
            ))
            .unwrap();
        feature.remove(0);
        let mut b = share("/media/b");
        b.label = "renamed".into();
        feature.update(0, b).unwrap();
        let kinds: Vec<_> = feature.pending_summary().iter().map(|c| c.kind).collect();
        assert!(kinds.contains(&ChangeKind::Removed));
        assert!(kinds.contains(&ChangeKind::Modified));
    }

    #[test]
    fn legacy_credentials_under_etc_nixos_are_flagged_and_tolerated_until_edited() {
        let mut leaking = share("/media/a");
        leaking.credentials = "/etc/nixos/smb-credentials".into();
        let mut feature = Remote::default();
        feature
            .load(Some(&serde_json::json!({ "items": [leaking] })))
            .unwrap();
        assert_eq!(feature.leaking_credentials().len(), 1);
        assert!(feature.validate().is_empty(), "untouched legacy path");
        let mut edited = feature.items()[0].clone();
        edited.credentials = "/etc/nixos/other".into();
        // `update` refuse directement ; on force l'état pour tester la validation.
        assert!(feature.update(0, edited.clone()).is_err());
        feature.current.as_mut().unwrap().items[0] = edited;
        assert_eq!(feature.validate().len(), 1);
    }
}
