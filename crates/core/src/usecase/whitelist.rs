//! Liste blanche des opérations sur fichiers (spec §4.7, §5.2).
//!
//! Calculée **uniquement** à partir des descripteurs du registre : ajouter un
//! panneau ne demande aucune modification ici. La même liste sert à
//! l'interface (avant l'envoi) et au helper (revalidation en root).
//!
//! | Origine | Opérations permises |
//! |---|---|
//! | socle (`plan.wiring`) | `write` de `customConfig/GLF-Apps/default.nix` ; `add_import` de `./GLF-Apps` dans `customConfig/default.nix` |
//! | panneau `p` | `write`/`delete` de `customConfig/GLF-Apps/p/<f>` pour `f` dans `managed_files` |
//! | panneau `p` | `write`/`edit_region` de `customized.nix` et `flake.nix`, `write` de `glf-customizer-state.nix` |
//! | panneau `p`, migration | `delete` d'un `legacy_files` de `p` situé sous `customConfig/` ; `remove_import` de son import (`./<f>`) dans `customConfig/default.nix` ; `remove_block` d'un bloc `fileSystems.…` de `hardware-configuration.nix` si `p` le déclare dans `legacy_files` |
//!
//! Tout le reste est refusé.

use std::collections::BTreeMap;

use glfos_panel_api::{FileOp, NixosPath, PanelDescriptor, GLF_APPS_DIR};

use crate::entity::ApplyPlan;

/// `customConfig/default.nix` : fichier de l'utilisateur, seule la ligne
/// d'import `./GLF-Apps` et les anciens imports y sont touchés (§4.6).
pub const CUSTOM_CONFIG_DEFAULT: &str = "customConfig/default.nix";
/// `customConfig/GLF-Apps/default.nix` : index généré (§4.6).
pub const GLF_APPS_INDEX: &str = "customConfig/GLF-Apps/default.nix";
/// Import ajouté dans `customConfig/default.nix`.
pub const GLF_APPS_IMPORT: &str = "./GLF-Apps";
/// `configuration.nix` : doit importer `./customConfig` (§4.6), jamais modifié.
pub const CONFIGURATION_NIX: &str = "configuration.nix";
/// Import de `customConfig/` attendu dans `configuration.nix`.
pub const CUSTOM_CONFIG_IMPORT: &str = "./customConfig";
/// `hardware-configuration.nix` : seulement le retrait de blocs migrés (§4.6).
pub const HARDWARE_CONFIGURATION: &str = "hardware-configuration.nix";
/// `customized.nix` (glf-customizer, transaction de glf-update, §5.1).
pub const CUSTOMIZED_NIX: &str = "customized.nix";
/// `glf-customizer-state.nix` (glf-customizer, transaction de glf-update, §5.1).
pub const CUSTOMIZER_STATE: &str = "glf-customizer-state.nix";
/// `flake.nix` (transaction de glf-update, §5.1).
pub const FLAKE_NIX: &str = "flake.nix";

/// Fichiers confiés à glf-update par le dossier préparé (§5.1, §5.5).
pub const STAGED_FILES: [&str; 3] = [CUSTOMIZED_NIX, CUSTOMIZER_STATE, FLAKE_NIX];

/// Préfixe des blocs que la migration peut retirer de `hardware-configuration.nix`.
const BLOCK_PREFIX: &str = "fileSystems.";

/// Opération refusée par la liste blanche.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{origin}: {kind} {path} is not allowed ({reason})")]
pub struct NotAllowed {
    /// `wiring` ou identifiant du panneau.
    pub origin: String,
    /// Nature de l'opération (`write`, `delete`…).
    pub kind: &'static str,
    /// Fichier visé.
    pub path: String,
    /// Raison, en anglais.
    pub reason: &'static str,
}

/// Liste blanche dérivée des descripteurs du registre.
#[derive(Debug, Clone)]
pub struct Whitelist {
    panels: BTreeMap<&'static str, &'static PanelDescriptor>,
}

impl Whitelist {
    /// Liste blanche des panneaux compilés (`glfos_registry::descriptors()`).
    pub fn new(descriptors: &[&'static PanelDescriptor]) -> Self {
        Whitelist {
            panels: descriptors.iter().map(|d| (d.id, *d)).collect(),
        }
    }

    /// Descripteur d'un panneau compilé.
    pub fn descriptor(&self, panel: &str) -> Option<&'static PanelDescriptor> {
        self.panels.get(panel).copied()
    }

    /// Descripteurs, triés par identifiant.
    pub fn descriptors(&self) -> impl Iterator<Item = &'static PanelDescriptor> + '_ {
        self.panels.values().copied()
    }

    /// Vérifie une opération du socle (`plan.wiring`).
    pub fn check_wiring(&self, op: &FileOp) -> Result<(), NotAllowed> {
        let refuse = |reason| Err(not_allowed("wiring", op, reason));
        match op {
            FileOp::Write { path, .. } if path.as_str() == GLF_APPS_INDEX => Ok(()),
            FileOp::AddImport { path, import, .. } if path.as_str() == CUSTOM_CONFIG_DEFAULT => {
                if import == GLF_APPS_IMPORT {
                    Ok(())
                } else {
                    refuse("only ./GLF-Apps can be imported")
                }
            }
            _ => refuse("not a wiring operation"),
        }
    }

    /// Vérifie une opération du panneau `panel`.
    pub fn check_panel(&self, panel: &str, op: &FileOp) -> Result<(), NotAllowed> {
        let refuse = |reason| Err(not_allowed(panel, op, reason));
        let Some(descriptor) = self.descriptor(panel) else {
            return refuse("unknown panel");
        };
        let path = op.path();
        if path.is_under(GLF_APPS_DIR) {
            return match op {
                FileOp::Write { .. } | FileOp::Delete { .. } if is_managed(descriptor, path) => {
                    Ok(())
                }
                FileOp::Write { .. } | FileOp::Delete { .. } => {
                    refuse("not a managed file of this panel")
                }
                _ => refuse("generated files are only written or deleted"),
            };
        }
        match (op, path.as_str()) {
            (FileOp::Write { .. } | FileOp::EditRegion { .. }, CUSTOMIZED_NIX | FLAKE_NIX)
            | (FileOp::Write { .. } | FileOp::EditKeys { .. }, CUSTOMIZER_STATE) => Ok(()),
            (FileOp::RemoveImport { import, .. }, CUSTOM_CONFIG_DEFAULT) => {
                if descriptor
                    .legacy_files
                    .iter()
                    .any(|f| legacy_import(f).as_deref() == Some(import.as_str()))
                {
                    Ok(())
                } else {
                    refuse("not the import of a legacy file of this panel")
                }
            }
            (FileOp::RemoveBlock { block, .. }, HARDWARE_CONFIGURATION) => {
                if !is_legacy(descriptor, path) {
                    refuse("not a legacy file of this panel")
                } else if !block.starts_with(BLOCK_PREFIX) || block.len() <= BLOCK_PREFIX.len() {
                    refuse("only fileSystems blocks can be removed")
                } else {
                    Ok(())
                }
            }
            (FileOp::Delete { .. }, _) => {
                if is_legacy(descriptor, path)
                    && path.is_under("customConfig")
                    && path.as_str() != CUSTOM_CONFIG_DEFAULT
                {
                    Ok(())
                } else {
                    refuse("only legacy files of this panel under customConfig/ can be deleted")
                }
            }
            _ => refuse("path or operation outside the whitelist"),
        }
    }

    /// Vérifie toutes les opérations d'un plan.
    pub fn check_plan(&self, plan: &ApplyPlan) -> Result<(), NotAllowed> {
        for op in &plan.wiring {
            self.check_wiring(op)?;
        }
        for panel in &plan.panels {
            for op in &panel.files {
                self.check_panel(&panel.panel, op)?;
            }
        }
        Ok(())
    }
}

fn not_allowed(origin: &str, op: &FileOp, reason: &'static str) -> NotAllowed {
    NotAllowed {
        origin: origin.to_owned(),
        kind: op.kind(),
        path: op.path().to_string(),
        reason,
    }
}

fn is_managed(descriptor: &PanelDescriptor, path: &NixosPath) -> bool {
    descriptor
        .managed_paths()
        .is_ok_and(|paths| paths.iter().any(|p| p == path))
}

fn is_legacy(descriptor: &PanelDescriptor, path: &NixosPath) -> bool {
    !path.is_under(GLF_APPS_DIR) && descriptor.legacy_files.iter().any(|f| *f == path.as_str())
}

/// Import d'un ancien fichier de `customConfig/` tel qu'écrit dans
/// `customConfig/default.nix` (`customConfig/samba.nix` → `./samba.nix`).
pub fn legacy_import(legacy_file: &str) -> Option<String> {
    let rest = legacy_file.strip_prefix("customConfig/")?;
    if rest.is_empty() || rest == "default.nix" || rest.starts_with("GLF-Apps") {
        return None;
    }
    Some(format!("./{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_panel_api::{ExpectedFile, PanelGroup};

    static FIREWALL: PanelDescriptor = PanelDescriptor {
        id: "firewall",
        title: "Firewall",
        icon_name: "x",
        group: PanelGroup::Network,
        order: 1,
        keywords: &[],
        managed_files: &["settings.json", "firewall.nix"],
        legacy_files: &["customConfig/firewall.nix"],
        data_version: 1,
    };
    static DISKS: PanelDescriptor = PanelDescriptor {
        id: "disks",
        title: "Disks",
        icon_name: "x",
        group: PanelGroup::Hardware,
        order: 1,
        keywords: &[],
        managed_files: &["settings.json", "disks.nix"],
        legacy_files: &["hardware-configuration.nix"],
        data_version: 1,
    };

    fn p(s: &str) -> NixosPath {
        NixosPath::new(s).unwrap()
    }
    fn write(path: &str) -> FileOp {
        FileOp::Write {
            path: p(path),
            content: String::new(),
            expected: ExpectedFile::Absent,
        }
    }
    fn delete(path: &str) -> FileOp {
        FileOp::Delete {
            path: p(path),
            expected: ExpectedFile::Absent,
        }
    }
    fn wl() -> Whitelist {
        Whitelist::new(&[&FIREWALL, &DISKS])
    }

    #[test]
    fn managed_files_only_for_their_panel() {
        let wl = wl();
        assert!(wl
            .check_panel(
                "firewall",
                &write("customConfig/GLF-Apps/firewall/firewall.nix")
            )
            .is_ok());
        assert!(wl
            .check_panel(
                "firewall",
                &delete("customConfig/GLF-Apps/firewall/settings.json")
            )
            .is_ok());
        assert!(wl
            .check_panel(
                "disks",
                &write("customConfig/GLF-Apps/firewall/firewall.nix")
            )
            .is_err());
        assert!(wl
            .check_panel(
                "firewall",
                &write("customConfig/GLF-Apps/firewall/other.nix")
            )
            .is_err());
        assert!(wl.check_panel("firewall", &write(GLF_APPS_INDEX)).is_err());
        assert!(wl
            .check_panel("ghost", &write("customConfig/GLF-Apps/ghost/x.nix"))
            .is_err());
    }

    #[test]
    fn wiring_operations() {
        let wl = wl();
        assert!(wl.check_wiring(&write(GLF_APPS_INDEX)).is_ok());
        let add = |import: &str| FileOp::AddImport {
            path: p(CUSTOM_CONFIG_DEFAULT),
            import: import.into(),
            expected: ExpectedFile::Absent,
        };
        assert!(wl.check_wiring(&add("./GLF-Apps")).is_ok());
        assert!(wl.check_wiring(&add("/etc/shadow")).is_err());
        assert!(wl.check_wiring(&write(CUSTOM_CONFIG_DEFAULT)).is_err());
        assert!(wl
            .check_wiring(&write("customConfig/GLF-Apps/firewall/firewall.nix"))
            .is_err());
    }

    #[test]
    fn root_files_and_user_files() {
        let wl = wl();
        assert!(wl.check_panel("firewall", &write(CUSTOMIZER_STATE)).is_ok());
        assert!(wl.check_panel("firewall", &write(FLAKE_NIX)).is_ok());
        assert!(wl
            .check_panel("firewall", &write("configuration.nix"))
            .is_err());
        assert!(wl
            .check_panel("firewall", &write(CUSTOM_CONFIG_DEFAULT))
            .is_err());
        assert!(wl.check_panel("firewall", &delete(FLAKE_NIX)).is_err());
        let region = FileOp::EditRegion {
            path: p(CUSTOMIZER_STATE),
            region: "x".into(),
            content: String::new(),
            expected: ExpectedFile::Absent,
        };
        assert!(wl.check_panel("firewall", &region).is_err());
    }

    #[test]
    fn edit_keys_only_on_the_state_file() {
        use glfos_panel_api::StateSection;
        let wl = wl();
        let keys = |path: &str| FileOp::EditKeys {
            path: p(path),
            section: StateSection::Advanced,
            set: Default::default(),
            remove: vec![],
            expected: ExpectedFile::Absent,
        };
        assert!(wl.check_panel("firewall", &keys(CUSTOMIZER_STATE)).is_ok());
        for other in [
            CUSTOMIZED_NIX,
            FLAKE_NIX,
            "configuration.nix",
            "customConfig/GLF-Apps/firewall/firewall.nix",
        ] {
            assert!(wl.check_panel("firewall", &keys(other)).is_err(), "{other}");
        }
    }

    #[test]
    fn migration_operations() {
        let wl = wl();
        assert!(wl
            .check_panel("firewall", &delete("customConfig/firewall.nix"))
            .is_ok());
        assert!(wl
            .check_panel("disks", &delete("customConfig/firewall.nix"))
            .is_err());
        assert!(wl
            .check_panel("disks", &delete(HARDWARE_CONFIGURATION))
            .is_err());
        let remove_import = |import: &str| FileOp::RemoveImport {
            path: p(CUSTOM_CONFIG_DEFAULT),
            import: import.into(),
            expected: ExpectedFile::Absent,
        };
        assert!(wl
            .check_panel("firewall", &remove_import("./firewall.nix"))
            .is_ok());
        assert!(wl
            .check_panel("firewall", &remove_import("./GLF-Apps"))
            .is_err());
        assert!(wl
            .check_panel("disks", &remove_import("./firewall.nix"))
            .is_err());
        let block = |panel: &str, b: &str| {
            wl.check_panel(
                panel,
                &FileOp::RemoveBlock {
                    path: p(HARDWARE_CONFIGURATION),
                    block: b.into(),
                    expected: ExpectedFile::Absent,
                },
            )
        };
        assert!(block("disks", "fileSystems.\"/data\"").is_ok());
        assert!(block("disks", "boot.loader").is_err());
        assert!(block("disks", "fileSystems.").is_err());
        assert!(block("firewall", "fileSystems.\"/data\"").is_err());
    }

    #[test]
    fn legacy_imports() {
        assert_eq!(
            legacy_import("customConfig/samba.nix").as_deref(),
            Some("./samba.nix")
        );
        assert_eq!(legacy_import("customConfig/default.nix"), None);
        assert_eq!(legacy_import("customConfig/GLF-Apps/x.nix"), None);
        assert_eq!(legacy_import("hardware-configuration.nix"), None);
    }
}
