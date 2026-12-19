//! Migration « version 0 » : reprise des montages que nix-disk avait écrits
//! dans `hardware-configuration.nix` (§4.6).
//!
//! Rien ne distingue les montages de nix-disk de ceux de
//! `nixos-generate-config` : tous les `fileSystems` sauf `/`, `/boot`, `/nix`
//! et leurs sous-points sont proposés, **chacun décochable**. La migration
//! écrit `disks.nix` et `settings.json` avec les montages gardés, puis retire
//! du fichier d'origine, bloc par bloc, ceux qu'elle a repris ; le reste du
//! fichier est conservé à l'octet près. Un montage décoché reste en place.
//!
//! La migration est construite à la demande depuis l'état **courant** de la
//! fonctionnalité `mounts` : un montage que l'utilisateur a ajouté ou retiré
//! avant d'appliquer est pris en compte, et `contribution()` n'écrit pas les
//! mêmes fichiers (le pipeline refuse deux écritures du même fichier).

use glfos_panel_api::{
    ChangeDescription, ChangeKind, FileOp, Migration, MigrationItem, PanelError,
};

use crate::files::ReadFile;
use crate::nix;
use crate::shared::MountEntry;
use crate::DESCRIPTOR;

/// Migration des montages de `hardware-configuration.nix`.
#[derive(Debug, Clone)]
pub struct LegacyDisksMigration {
    /// Fichier d'origine.
    pub hardware: ReadFile,
    /// Où écrire `settings.json`.
    pub settings: ReadFile,
    /// Où écrire `disks.nix`.
    pub nix: ReadFile,
    /// Montages proposés, tels que lus.
    pub candidates: Vec<MountEntry>,
    /// Montages courants de la fonctionnalité (candidats gardés et ajouts).
    pub current: Vec<MountEntry>,
}

/// Bloc à retirer, désigné par son chemin d'attribut.
pub fn block_name(mount_point: &str) -> String {
    format!("fileSystems.\"{mount_point}\"")
}

impl Migration for LegacyDisksMigration {
    fn id(&self) -> &'static str {
        "disks-v0-nix-disk"
    }

    fn source_version(&self) -> u32 {
        0
    }

    fn target_version(&self) -> u32 {
        DESCRIPTOR.data_version
    }

    fn describe(&self) -> String {
        self.change().summary
    }

    fn change(&self) -> ChangeDescription {
        ChangeDescription::templated(
            ChangeKind::Migration,
            "Move the mounts of {0} to {1}",
            [self.hardware.path.to_string(), DESCRIPTOR.glf_apps_dir()],
        )
    }

    fn items(&self) -> Vec<MigrationItem> {
        self.candidates
            .iter()
            .map(|m| MigrationItem {
                id: m.mount_point.clone(),
                description: format!("Mount {} on {}", m.device, m.mount_point),
                optional: true,
            })
            .collect()
    }

    fn operations(&self, excluded: &[String]) -> Result<Vec<FileOp>, PanelError> {
        let kept = |mp: &str| !excluded.iter().any(|e| e == mp);
        let mounts: Vec<MountEntry> = self
            .current
            .iter()
            .filter(|m| kept(&m.mount_point))
            .cloned()
            .collect();
        let sections = nix::sections_of(&mounts).map_err(PanelError::Other)?;
        let nix_text = nix::render(&mounts);
        let json = nix::encode_sections(sections, &nix_text);
        let mut ops = vec![
            FileOp::Write {
                path: self.nix.path.clone(),
                content: nix_text,
                expected: self.nix.expected.clone(),
            },
            FileOp::Write {
                path: self.settings.path.clone(),
                content: json,
                expected: self.settings.expected.clone(),
            },
        ];
        for candidate in self.candidates.iter().filter(|m| kept(&m.mount_point)) {
            ops.push(FileOp::RemoveBlock {
                path: self.hardware.path.clone(),
                block: block_name(&candidate.mount_point),
                expected: self.hardware.expected.clone(),
            });
        }
        Ok(ops)
    }
}
