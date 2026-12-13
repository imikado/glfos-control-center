#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Porte `icon_theme_test.py` de glfos-nix-samba (TEST-20) : toutes les
//! icônes `*-symbolic` citées dans les sources de l'interface se résolvent
//! dans le thème, sans dépendre d'un thème Adwaita installé (§7).

#[path = "../../ui-kit/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Noms `xxx-symbolic` entre guillemets dans le code de l'interface.
fn symbolic_names() -> BTreeSet<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&root.join("crates/app/src"), &mut files);
    rust_files(&root.join("crates/ui-kit/src"), &mut files);
    if let Ok(panels) = std::fs::read_dir(root.join("panels")) {
        for p in panels.flatten() {
            rust_files(&p.path().join("ui/src"), &mut files);
        }
    }
    // Icônes livrées par les panneaux (`panels/*/data/icons/<nom>.svg`, installées
    // par `package.nix`) : elles n'ont pas à exister dans Adwaita.
    let shipped = |name: &str| {
        std::fs::read_dir(root.join("panels"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|p| {
                p.path()
                    .join("data/icons")
                    .join(format!("{name}.svg"))
                    .is_file()
            })
    };
    let mut names = BTreeSet::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        // Le code de test (fixtures d'icônes factices) n'est pas livré.
        let text = text
            .split("#[cfg(test)]")
            .next()
            .unwrap_or_default()
            .to_owned();
        for part in text.split('"').skip(1).step_by(2) {
            if part.ends_with("-symbolic")
                && !shipped(part)
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                names.insert(part.to_string());
            }
        }
    }
    names
}

/// Dossier `share/` contenant le thème Adwaita (système GLF OS ou environnement
/// Nix), s'il y en a un.
fn adwaita_share() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var("XDG_DATA_DIRS")
        .unwrap_or_default()
        .split(':')
        .map(PathBuf::from)
        .collect();
    dirs.push("/run/current-system/sw/share".into());
    dirs.push("/usr/share".into());
    dirs.into_iter()
        .find(|d| d.join("icons/Adwaita/index.theme").is_file())
}

#[test]
fn symbolic_icons_resolve_in_the_theme() {
    let names = symbolic_names();
    assert!(names.len() > 4, "icon scan found too few names: {names:?}");
    if !common::init() {
        return;
    }
    let Some(share) = adwaita_share() else {
        assert!(
            std::env::var_os("GLFOS_CC_REQUIRE_DISPLAY").is_none(),
            "no Adwaita icon theme found"
        );
        eprintln!("SKIPPED: no Adwaita icon theme on this machine");
        return;
    };
    let display = gtk::gdk::Display::default().unwrap();
    let theme = gtk::IconTheme::for_display(&display);
    // Un bureau qui n'est pas GNOME (KDE/Breeze) : le thème choisi n'est pas
    // Adwaita, mais Adwaita reste dans le chemin des icônes (héritage `hicolor`
    // puis recherche dans les dossiers de données de l'application).
    theme.add_search_path(share.join("icons"));
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_icon_theme_name(Some("Adwaita"));
    }
    let missing: Vec<&String> = names
        .iter()
        .filter(|n| !KNOWN_MISSING.iter().any(|(k, _)| k == n))
        .filter(|n| !theme.has_icon(n))
        .collect();
    assert!(
        missing.is_empty(),
        "symbolic icons not found in Adwaita (typo, or icon to ship with the application): {missing:?}"
    );
}

/// Icônes absentes d'Adwaita et déjà signalées : le test principal les tolère,
/// `known_missing_icons_are_fixed` (ignoré) les exige résolues. Retirer l'entrée
/// quand le bogue est corrigé.
const KNOWN_MISSING: &[(&str, &str)] = &[("emblem-synchronizing-symbolic", "BUG-TEST-20-001")];

#[test]
#[ignore = "BUG-TEST-20-001: emblem-synchronizing-symbolic is not in Adwaita"]
fn known_missing_icons_are_fixed() {
    if !common::init() {
        return;
    }
    let Some(share) = adwaita_share() else {
        return;
    };
    let theme = gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap());
    theme.add_search_path(share.join("icons"));
    for (name, bug) in KNOWN_MISSING {
        assert!(theme.has_icon(name), "{name} still missing ({bug})");
    }
}
