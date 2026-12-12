//! `cargo xtask desktop` : un fichier `.desktop` par panneau (§3.4, §4.7),
//! à partir de son descripteur et de `panels/<id>/data/panel.desktop`.
//!
//! Les fichiers produits sont valides tels quels (anglais) et servent de
//! modèles à `msgfmt --desktop`, qui les traduit à l'installation
//! (`package.nix`).

use std::path::Path;

use crate::descriptors::Descriptor;
use crate::util::{read, rel, write, Result};

/// App-id (§9).
pub const APP_ID: &str = "org.glfos.ControlCenter";

/// Clés que le fragment d'un panneau ne peut pas redéfinir : elles viennent
/// du descripteur.
const RESERVED_KEYS: &[&str] = &[
    "Type",
    "Name",
    "Exec",
    "Icon",
    "NoDisplay",
    "StartupWMClass",
];

/// Nom du fichier `.desktop` d'un panneau.
pub fn file_name(id: &str) -> String {
    format!("{APP_ID}.{id}.desktop")
}

/// Lit le fragment `panel.desktop` d'un panneau : lignes `Clé=Valeur`.
pub fn parse_fragment(text: &str, origin: &str) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("{origin}:{}: expected Key=Value, got {line:?}", n + 1))?;
        let key = key.trim();
        if RESERVED_KEYS.contains(&key) {
            return Err(format!(
                "{origin}:{}: {key} comes from the panel descriptor and cannot be set here",
                n + 1
            ));
        }
        out.push((key.to_owned(), value.trim().to_owned()));
    }
    Ok(out)
}

/// Contenu du `.desktop` d'un panneau.
pub fn render(d: &Descriptor, fragment: &[(String, String)]) -> String {
    let mut categories = String::from("Settings;");
    if d.group == "hardware" {
        categories.push_str("HardwareSettings;");
    }
    let keywords: String = d.keywords.iter().map(|k| format!("{k};")).collect();
    let mut entries: Vec<(String, String)> = vec![
        ("Type".into(), "Application".into()),
        ("Name".into(), d.title.clone()),
        ("Comment".into(), "Settings of GLF OS".into()),
        (
            "Exec".into(),
            format!("glfos-control-center --panel {}", d.id),
        ),
        ("Icon".into(), d.icon_name.clone()),
        ("Terminal".into(), "false".into()),
        ("NoDisplay".into(), "false".into()),
        ("Categories".into(), categories),
        ("Keywords".into(), keywords),
        ("StartupNotify".into(), "true".into()),
        ("StartupWMClass".into(), APP_ID.into()),
        ("X-GLFOS-ControlCenter-Panel".into(), d.id.clone()),
    ];
    for (key, value) in fragment {
        match entries.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value.clone(),
            None => entries.push((key.clone(), value.clone())),
        }
    }
    let mut out = String::from("[Desktop Entry]\n");
    for (key, value) in entries {
        if !value.is_empty() {
            out.push_str(&format!("{key}={value}\n"));
        }
    }
    out
}

/// Écrit les `.desktop` de tous les panneaux dans `out_dir` (les anciens
/// `.desktop` de panneaux de ce dossier sont retirés).
pub fn generate(root: &Path, descriptors: &[Descriptor], out_dir: &Path) -> Result<Vec<String>> {
    if let Ok(entries) = std::fs::read_dir(out_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("{APP_ID}.")) && name.ends_with(".desktop") {
                std::fs::remove_file(entry.path())
                    .map_err(|e| format!("cannot remove {name}: {e}"))?;
            }
        }
    }
    let mut report = Vec::new();
    for d in descriptors {
        let fragment_path = root.join("panels").join(&d.id).join("data/panel.desktop");
        let fragment = if fragment_path.exists() {
            parse_fragment(&read(&fragment_path)?, &rel(root, &fragment_path))?
        } else {
            Vec::new()
        };
        let path = out_dir.join(file_name(&d.id));
        write(&path, &render(d, &fragment))?;
        report.push(rel(root, &path));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d() -> Descriptor {
        Descriptor {
            id: "disks".into(),
            title: "Disks".into(),
            icon_name: "drive-harddisk-symbolic".into(),
            group: "hardware".into(),
            keywords: vec!["disk".into(), "mount".into()],
        }
    }

    #[test]
    fn desktop_entry_from_descriptor() {
        let text = render(&d(), &[]);
        assert!(text.starts_with("[Desktop Entry]\nType=Application\nName=Disks\n"));
        assert!(text.contains("Exec=glfos-control-center --panel disks\n"));
        assert!(text.contains("Keywords=disk;mount;\n"));
        assert!(text.contains("Categories=Settings;HardwareSettings;\n"));
        assert!(text.contains("NoDisplay=false\n"));
    }

    #[test]
    fn fragment_overrides_and_extends() {
        let f = parse_fragment("# c\nComment=Mount your disks\nX-Extra=1\n", "f").unwrap();
        let text = render(&d(), &f);
        assert!(text.contains("Comment=Mount your disks\n"));
        assert!(!text.contains("Settings of GLF OS"));
        assert!(text.ends_with("X-Extra=1\n"));
        assert!(parse_fragment("Exec=rm -rf /\n", "f").is_err());
        assert!(parse_fragment("no equal sign\n", "f").is_err());
    }
}
