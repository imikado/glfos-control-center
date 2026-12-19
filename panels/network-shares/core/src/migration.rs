//! Migration « version 0 » : reprise des fichiers de glfos-nix-samba
//! (`customConfig/samba.nix`, `samba_setup.nix`, `samba-server.nix`, §4.6).
//! Les partages lus sont écrits par la contribution du panneau dans
//! `GLF-Apps/network-shares/` ; cette migration retire les anciens fichiers
//! et leurs imports de `customConfig/default.nix` (obligatoire : sinon
//! `fileSystems` et `services.samba` seraient définis deux fois).
//! Idempotente : sans ancien fichier, aucune opération.

use glfos_nix::imports::remove_imports;
use glfos_panel_api::{
    ChangeDescription, ChangeKind, FileOp, Migration, MigrationItem, PanelError,
};

use crate::files::{ReadFile, Snapshot};
use crate::shared::LEGACY_IMPORTS;
use crate::DESCRIPTOR;

/// Migration capturée au chargement.
#[derive(Debug, Clone)]
pub struct LegacySambaMigration {
    /// Anciens fichiers présents.
    pub legacy: Vec<ReadFile>,
    /// `customConfig/default.nix` et les imports qu'il faut y retirer.
    pub default_nix: Option<(ReadFile, Vec<String>)>,
}

impl LegacySambaMigration {
    /// `Ok(None)` : rien à migrer. `Err` : `default.nix` illisible, l'import
    /// ne pourrait pas être retiré : la migration n'est pas proposée.
    pub fn detect(snapshot: &Snapshot) -> Result<Option<Self>, String> {
        let legacy: Vec<ReadFile> = [
            &snapshot.legacy_client,
            &snapshot.legacy_setup,
            &snapshot.legacy_server,
        ]
        .into_iter()
        .filter(|f| f.content.is_some())
        .cloned()
        .collect();
        if legacy.is_empty() {
            return Ok(None);
        }
        let default_nix = match &snapshot.default_nix {
            Some(file) => match file.text() {
                Some(text) => {
                    let (_, removed) = remove_imports(&text, &LEGACY_IMPORTS)
                        .map_err(|e| format!("customConfig/default.nix: {e}"))?;
                    (!removed.is_empty()).then(|| (file.clone(), removed))
                }
                None => None,
            },
            None => None,
        };
        Ok(Some(LegacySambaMigration {
            legacy,
            default_nix,
        }))
    }
}

impl Migration for LegacySambaMigration {
    fn id(&self) -> &'static str {
        "network-shares-v0-nix-samba"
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
            "Move the Samba files to {0}",
            [DESCRIPTOR.glf_apps_dir()],
        )
    }

    fn items(&self) -> Vec<MigrationItem> {
        self.legacy
            .iter()
            .map(|f| MigrationItem {
                id: f.path.to_string(),
                description: format!("Remove {} and its import", f.path),
                optional: false,
            })
            .collect()
    }

    fn operations(&self, excluded: &[String]) -> Result<Vec<FileOp>, PanelError> {
        if !excluded.is_empty() {
            return Err(PanelError::Other(
                "the old Samba files cannot be excluded: they would be defined twice".into(),
            ));
        }
        let mut ops = Vec::new();
        if let Some((default_nix, imports)) = &self.default_nix {
            for import in imports {
                ops.push(FileOp::RemoveImport {
                    path: default_nix.path.clone(),
                    import: import.clone(),
                    expected: default_nix.expected.clone(),
                });
            }
        }
        for file in &self.legacy {
            ops.push(FileOp::Delete {
                path: file.path.clone(),
                expected: file.expected.clone(),
            });
        }
        Ok(ops)
    }
}
