//! Lecture des informations du système, à travers le port `FileSystem`
//! (§4.3). Une lecture impossible donne `Reading::Unavailable`, jamais une
//! valeur vide.

use std::path::Path;

use glfos_core::contract::{FileSystem, PortError};
use glfos_core::SystemPaths;
use glfos_panel_api::PanelError;

use super::domain::{current_generation, parse_os_release};
use crate::shared::{Facts, Reading};

fn read_text(fs: &dyn FileSystem, path: &Path) -> Result<Option<String>, PanelError> {
    fs.read(path)
        .map(|bytes| bytes.map(|b| String::from_utf8_lossy(&b).into_owned()))
        .map_err(|e| match e {
            PortError::Io { path, message } => PanelError::Read { path, message },
            other => PanelError::Read {
                path: path.to_path_buf(),
                message: other.to_string(),
            },
        })
}

fn generation(fs: &dyn FileSystem, paths: &SystemPaths) -> Reading {
    let profiles = paths.root.join("nix/var/nix/profiles");
    let reading = (|| -> Result<Option<u32>, String> {
        // La génération active est la cible de `/run/current-system`.
        let active = std::fs::read_link(&paths.current_system).map_err(|e| e.to_string())?;
        let names = fs.list_dir(&profiles).map_err(|e| e.to_string())?;
        let links: Vec<(String, String)> = names
            .into_iter()
            .filter(|n| n.starts_with("system-") && n.ends_with("-link"))
            .filter_map(|name| {
                let target = std::fs::read_link(profiles.join(&name)).ok()?;
                Some((name, target.to_string_lossy().into_owned()))
            })
            .collect();
        Ok(current_generation(&active.to_string_lossy(), &links))
    })();
    match reading {
        Ok(Some(number)) => Reading::Known(number.to_string()),
        Ok(None) => Reading::Unavailable("the active generation is not in the profile".to_owned()),
        Err(reason) => Reading::Unavailable(reason),
    }
}

/// Lit `os-release` et la génération courante. Une erreur de lecture est une
/// erreur (le panneau passera en `Degraded`) ; un fichier absent est une
/// information inconnue.
pub fn read_facts(fs: &dyn FileSystem, paths: &SystemPaths) -> Result<Facts, PanelError> {
    let os = read_text(fs, &paths.root.join("etc/os-release"))?;
    let field = |name: &str| -> Reading {
        match &os {
            Some(content) => Reading::from_text(
                parse_os_release(content).remove(name),
                "field missing in os-release",
            ),
            None => Reading::Unavailable("/etc/os-release is missing".to_owned()),
        }
    };
    Ok(Facts {
        os_name: field("PRETTY_NAME"),
        os_version: field("VERSION_ID"),
        build: field("BUILD_ID"),
        generation: generation(fs, paths),
    })
}
