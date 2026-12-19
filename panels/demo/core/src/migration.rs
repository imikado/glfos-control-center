//! Migration « version 0 » : reprise de l'ancien `customConfig/demo.nix`
//! (exemple du mécanisme de §4.6 : suppression de l'ancien fichier et retrait
//! de son import, le nouveau module étant écrit par la contribution).

use glfos_panel_api::{
    ChangeDescription, ChangeKind, FileOp, Migration, MigrationItem, PanelError,
};

use crate::message::infrastructure::{ReadFile, LEGACY_IMPORT};
use crate::DESCRIPTOR;

/// Migration de l'ancien fichier, capturée au chargement.
#[derive(Debug, Clone)]
pub struct LegacyDemoMigration {
    /// Ancien fichier (présent).
    pub legacy: ReadFile,
    /// `customConfig/default.nix`, s'il importe l'ancien fichier.
    pub default_nix: Option<ReadFile>,
}

impl LegacyDemoMigration {
    /// Construit la migration si l'ancien fichier existe ; `None` sinon
    /// (système déjà migré : aucune opération, idempotence).
    pub fn detect(legacy: &ReadFile, default_nix: Option<&ReadFile>) -> Option<Self> {
        legacy.content.as_ref()?;
        let imports_legacy = default_nix.filter(|f| {
            f.content
                .as_deref()
                .is_some_and(|c| String::from_utf8_lossy(c).contains(LEGACY_IMPORT))
        });
        Some(LegacyDemoMigration {
            legacy: legacy.clone(),
            default_nix: imports_legacy.cloned(),
        })
    }
}

impl Migration for LegacyDemoMigration {
    fn id(&self) -> &'static str {
        "demo-v0-legacy"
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
            "Move {0} to {1}",
            [self.legacy.path.to_string(), DESCRIPTOR.glf_apps_dir()],
        )
    }

    fn items(&self) -> Vec<MigrationItem> {
        vec![MigrationItem {
            id: self.legacy.path.to_string(),
            description: format!("Remove {} and its import", self.legacy.path),
            optional: false,
        }]
    }

    fn operations(&self, excluded: &[String]) -> Result<Vec<FileOp>, PanelError> {
        if excluded.iter().any(|e| e == self.legacy.path.as_str()) {
            return Err(PanelError::Other(
                "the legacy demo file cannot be excluded".into(),
            ));
        }
        let mut ops = Vec::new();
        if let Some(default_nix) = &self.default_nix {
            ops.push(FileOp::RemoveImport {
                path: default_nix.path.clone(),
                import: LEGACY_IMPORT.to_owned(),
                expected: default_nix.expected.clone(),
            });
        }
        ops.push(FileOp::Delete {
            path: self.legacy.path.clone(),
            expected: self.legacy.expected.clone(),
        });
        Ok(ops)
    }
}
