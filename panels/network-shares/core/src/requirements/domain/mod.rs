//! Domaine de la fonctionnalité `requirements` : prérequis du client CIFS
//! (`cifs-utils`, wrapper setuid de `mount.cifs`). **Sans E/S.**
//!
//! Porté de `requirements_domain.py`. Les imports dans
//! `customConfig/default.nix` ne sont plus gérés ici : le socle branche
//! `./GLF-Apps` et la migration retire les anciens imports.

use glfos_nix::syntax::bindings;
use glfos_nix::NixDocument;

/// Ce qui manque à un `samba.nix` pour que les montages CIFS fonctionnent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// `cifs-utils` n'est pas dans `environment.systemPackages`.
    Package,
    /// Le wrapper setuid `security.wrappers."mount.cifs"` est absent.
    Wrapper,
}

impl Missing {
    /// Explication (msgid).
    pub fn message(self) -> &'static str {
        match self {
            Missing::Package => "cifs-utils is not installed by the configuration",
            Missing::Wrapper => "The setuid wrapper of mount.cifs is missing",
        }
    }
}

/// Prérequis manquants dans le texte d'un `samba.nix` (ou d'un ancien
/// `samba_setup.nix`). Un texte illisible n'est pas jugé ici (`Err`).
pub fn missing(text: &str) -> Result<Vec<Missing>, String> {
    let doc = NixDocument::parse(text).map_err(|e| e.to_string())?;
    let body = doc.module_body().map_err(|e| e.to_string())?;
    let mut package = false;
    let mut wrapper = false;
    for binding in bindings(&body) {
        if binding.is(&["environment", "systemPackages"])
            && binding.value.to_string().contains("cifs-utils")
        {
            package = true;
        }
        if binding.starts_with(&["security", "wrappers", "mount.cifs"]) {
            wrapper = true;
        }
    }
    let mut out = Vec::new();
    if !package {
        out.push(Missing::Package);
    }
    if !wrapper {
        out.push(Missing::Wrapper);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETUP: &str = "{ pkgs, lib, ... }:\n{\n  environment.systemPackages = [ pkgs.cifs-utils ];\n  security.wrappers.\"mount.cifs\" = {\n    setuid = true;\n    owner = \"root\";\n    group = \"root\";\n    source = \"${lib.getBin pkgs.cifs-utils}/bin/mount.cifs\";\n  };\n}\n";

    #[test]
    fn the_legacy_setup_file_satisfies_the_requirements() {
        assert_eq!(missing(SETUP).unwrap(), vec![]);
    }

    #[test]
    fn empty_and_partial_files_are_missing_things() {
        assert_eq!(
            missing("{}").unwrap(),
            vec![Missing::Package, Missing::Wrapper]
        );
        let only_pkg = "{ pkgs, ... }: { environment.systemPackages = [ pkgs.cifs-utils ]; }";
        assert_eq!(missing(only_pkg).unwrap(), vec![Missing::Wrapper]);
        assert!(missing("{ a = ; }").is_err());
    }
}
