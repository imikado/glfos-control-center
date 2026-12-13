//! Outils partagés des tests boîte noire de `glfos-core` (TEST-02).
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use glfos_core::usecase::{NixEditor, ReadFile, WiringState};
use glfos_panel_api::{NixosPath, PanelDescriptor, PanelGroup};

/// Éditeur Nix de test, purement textuel : `glfos-core` ne peut pas dépendre
/// de `glfos-nix` (l'éditeur réel est testé par le helper). Imports reconnus
/// sur une ligne `imports = [ … ];` ; corps en `mkMerge` refusé.
pub struct TextEditor;

impl NixEditor for TextEditor {
    fn render_index(&self, modules: &[String]) -> Result<String, String> {
        Ok(format!(
            "# glfos-control-center: panel=glf-apps version=1\n{{ ... }}:\n{{\n  imports = [ {} ];\n}}\n",
            modules.join(" ")
        ))
    }
    fn has_import(&self, source: &str, import: &str) -> Result<bool, String> {
        if source.contains("mkMerge") {
            return Err("body is lib.mkMerge".into());
        }
        if source.contains("imports =") && source.contains("++") {
            return Err("imports is computed".into());
        }
        Ok(source
            .lines()
            .any(|l| l.contains("imports") && l.split_whitespace().any(|w| w == import)))
    }
    fn add_import(&self, source: &str, import: &str) -> Result<String, String> {
        if self.has_import(source, import)? {
            return Ok(source.to_owned());
        }
        let at = source.find("{\n").ok_or("no attrset")? + 2;
        Ok(format!(
            "{}  imports = [ {import} ];\n{}",
            &source[..at],
            &source[at..]
        ))
    }
    fn remove_import(&self, source: &str, import: &str) -> Result<String, String> {
        Ok(source.replace(&format!(" {import}"), ""))
    }
    fn replace_region(&self, source: &str, _region: &str, _body: &str) -> Result<String, String> {
        Ok(source.to_owned())
    }
    fn remove_block(&self, source: &str, _block: &str) -> Result<String, String> {
        Ok(source.to_owned())
    }
    fn flake_configuration(&self, _: &str) -> String {
        "GLF-OS".into()
    }
    fn flake_schema_supported(&self, flake: &str) -> bool {
        flake.starts_with("# GLF-FLAKE-SCHEMA: 2")
    }
}

macro_rules! descriptor {
    ($name:ident, $id:literal, $files:expr, $version:literal) => {
        pub static $name: PanelDescriptor = PanelDescriptor {
            id: $id,
            title: $id,
            icon_name: "x",
            group: PanelGroup::System,
            order: 1,
            keywords: &[],
            managed_files: $files,
            legacy_files: &[],
            data_version: $version,
        };
    };
}

descriptor!(ALPHA, "alpha", &["settings.json", "alpha.nix"], 1);
descriptor!(BETA, "beta", &["beta.nix"], 2);
descriptor!(GAMMA, "gamma", &["gamma.nix", "settings.json"], 3);
descriptor!(DELTA, "delta", &["delta.nix"], 1);
descriptor!(EPSILON, "epsilon", &["epsilon.nix"], 7);

/// Registre de test.
pub static DESCRIPTORS: [&PanelDescriptor; 5] = [&ALPHA, &BETA, &GAMMA, &DELTA, &EPSILON];

pub fn p(s: &str) -> NixosPath {
    NixosPath::new(s).unwrap()
}

/// `customConfig/default.nix` de l'installeur (sans `imports`).
pub const INSTALLER: &str = "{ lib, ... }:\n{\n  environment.systemPackages = [ ];\n}\n";

/// Système fraîchement installé : pas de GLF-Apps, import absent.
pub fn wiring_installer() -> WiringState {
    WiringState {
        index: ReadFile::new(p("customConfig/GLF-Apps/default.nix"), None),
        custom_default: ReadFile::new(
            p("customConfig/default.nix"),
            Some(INSTALLER.as_bytes().to_vec()),
        ),
        configuration: ReadFile::new(
            p("configuration.nix"),
            Some(b"{\n  imports = [ ./hardware-configuration.nix ./customConfig ];\n}\n".to_vec()),
        ),
        existing_modules: BTreeSet::new(),
    }
}
