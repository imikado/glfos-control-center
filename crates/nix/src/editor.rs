//! Adaptateur [`NixEditor`] au-dessus des modules de cette crate.
//!
//! Le trait vit dans `glfos-core` (qui ne peut pas dépendre de `glfos-nix`) ;
//! cet adaptateur relie ses opérations aux fonctions d'édition. L'interface et
//! le helper l'utilisent tous deux : ils doivent calculer le même
//! `GLF-Apps/default.nix` (spec §4.6).

use crate::blocks;
use crate::flake;
use crate::imports::{self, ImportError, GLF_APPS_IMPORT};
use crate::regions::{self, RegionKind};
use crate::statekeys;
use glfos_core::usecase::NixEditor;
use glfos_panel_api::{KeyValue, StateSection};
use std::collections::BTreeMap;

/// Adaptateur sans état.
#[derive(Debug, Clone, Copy, Default)]
pub struct GlfosNixEditor;

/// Nom de région du plan (`FileOp::EditRegion::region`) → région connue.
fn region_kind(name: &str) -> Option<RegionKind> {
    match name {
        "glf-customizer managed" => Some(RegionKind::Managed),
        "glf-customizer persistent" => Some(RegionKind::Persistent),
        _ => None,
    }
}

/// `fileSystems."/data"` → `/data`.
fn mount_point(block: &str) -> Option<&str> {
    let rest = block.strip_prefix("fileSystems.\"")?.strip_suffix('"')?;
    (!rest.is_empty() && !rest.contains('"')).then_some(rest)
}

impl NixEditor for GlfosNixEditor {
    fn render_index(&self, modules: &[String]) -> Result<String, String> {
        let refs: Vec<&str> = modules.iter().map(String::as_str).collect();
        imports::render_index(&refs).map_err(|e| e.to_string())
    }

    fn has_import(&self, source: &str, import: &str) -> Result<bool, String> {
        if import == GLF_APPS_IMPORT {
            return imports::has_glf_apps(source).map_err(|e| e.to_string());
        }
        // Lecture seule : un retrait à blanc dit si l'import est présent.
        match imports::remove_imports(source, &[import]) {
            Ok((_, removed)) => Ok(!removed.is_empty()),
            Err(ImportError::LegacyInComputedImports(_)) => Ok(true),
            Err(e) => Err(e.to_string()),
        }
    }

    fn add_import(&self, source: &str, import: &str) -> Result<String, String> {
        if import != GLF_APPS_IMPORT {
            return Err(format!("adding the import {import} is not supported"));
        }
        imports::ensure_glf_apps(source).map_err(|e| e.to_string())
    }

    fn remove_import(&self, source: &str, import: &str) -> Result<String, String> {
        imports::remove_imports(source, &[import])
            .map(|(out, _)| out)
            .map_err(|e| e.to_string())
    }

    fn replace_region(&self, source: &str, region: &str, body: &str) -> Result<String, String> {
        let kind = region_kind(region).ok_or_else(|| format!("unknown region {region:?}"))?;
        regions::replace(source, kind, &regions::render(kind, body))
            .ok_or_else(|| format!("region {region:?} not found"))
    }

    fn remove_block(&self, source: &str, block: &str) -> Result<String, String> {
        let mp = mount_point(block).ok_or_else(|| format!("unsupported block {block:?}"))?;
        blocks::remove_file_systems(source, &[mp]).map_err(|e| e.to_string())
    }

    fn edit_keys(
        &self,
        source: &str,
        section: StateSection,
        set: &BTreeMap<String, KeyValue>,
        remove: &[String],
    ) -> Result<String, String> {
        statekeys::edit_keys(source, section, set, remove)
    }

    fn flake_configuration(&self, flake: &str) -> String {
        flake::configuration_name(flake)
    }

    fn flake_schema_supported(&self, flake: &str) -> bool {
        flake::is_supported(flake)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_and_index() {
        let e = GlfosNixEditor;
        let src = "{ ... }:\n{\n  imports = [\n    ./dev.nix\n    ./firewall.nix\n  ];\n}\n";
        assert_eq!(e.has_import(src, "./GLF-Apps"), Ok(false));
        assert_eq!(e.has_import(src, "./firewall.nix"), Ok(true));
        assert_eq!(e.has_import(src, "./samba.nix"), Ok(false));
        let added = e.add_import(src, "./GLF-Apps").unwrap();
        assert_eq!(e.has_import(&added, "./GLF-Apps"), Ok(true));
        assert_eq!(e.add_import(&added, "./GLF-Apps").unwrap(), added);
        let removed = e.remove_import(&added, "./firewall.nix").unwrap();
        assert_eq!(e.has_import(&removed, "./firewall.nix"), Ok(false));
        assert!(e.add_import(src, "./other.nix").is_err());
        let computed = "{ lib, ... }: { imports = [ ./a.nix ] ++ lib.optional true ./b.nix; }";
        assert!(e.add_import(computed, "./GLF-Apps").is_err());

        let index = e.render_index(&["./demo/demo.nix".to_owned()]).unwrap();
        assert!(index.contains("    ./demo/demo.nix\n"));
        assert!(e.render_index(&[]).is_ok());
    }

    #[test]
    fn regions_and_blocks() {
        let e = GlfosNixEditor;
        let src = "{\n  # >>> glf-customizer managed >>>\n  old = 1;\n  # <<< glf-customizer managed <<<\n  mine = 2;\n}\n";
        let out = e
            .replace_region(src, "glf-customizer managed", "  new = 1;\n")
            .unwrap();
        assert!(out.contains("  new = 1;\n") && !out.contains("old") && out.contains("mine = 2"));
        assert!(e
            .replace_region(src, "glf-customizer persistent", "")
            .is_err());
        assert!(e.replace_region(src, "other", "").is_err());

        let hw = "{\n  fileSystems.\"/data\".device = \"x\";\n  b = 1;\n}\n";
        assert_eq!(
            e.remove_block(hw, "fileSystems.\"/data\"").unwrap(),
            "{\n  b = 1;\n}\n"
        );
        assert!(e.remove_block(hw, "fileSystems.\"/z\"").is_err());
        assert!(e.remove_block(hw, "swapDevices").is_err());
    }

    #[test]
    fn flake() {
        let e = GlfosNixEditor;
        assert_eq!(e.flake_configuration("{ }"), "GLF-OS");
        assert!(!e.flake_schema_supported("{ }"));
        assert!(e.flake_schema_supported("# GLF-FLAKE-SCHEMA: 2\n{ }"));
    }
}
