//! `cargo xtask check-architecture` de bout en bout, sur un petit workspace
//! jetable : vrai `cargo metadata`, vraies sources. Chaque violation
//! volontaire doit être signalée, et le même workspace sans elles doit passer.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use xtask::architecture::check;

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn manifest(name: &str, deps: &[(&str, &str)]) -> String {
    let mut out = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\npublish = false\n\n[dependencies]\n"
    );
    for (dep, path) in deps {
        out.push_str(&format!("{dep} = {{ path = \"{path}\" }}\n"));
    }
    out
}

const CLIPPY: &str = "allow-unwrap-in-tests = true\nallow-expect-in-tests = true\ndisallowed-methods = []\ndisallowed-types = []\n";

/// Workspace : une fausse crate `gtk4`, un helper, deux panneaux (`a`, `b`).
/// `violations` : ajoute une violation de chaque règle.
fn workspace(name: &str, violations: bool) -> PathBuf {
    let root = std::env::temp_dir().join(format!("xtask-arch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write(
        &root,
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"gtk4\", \"helper\", \"panels/a/core\", \"panels/a/ui\", \"panels/b/core\", \"panels/b/ui\"]\n",
    );
    write(&root, "gtk4/Cargo.toml", &manifest("gtk4", &[]));
    write(&root, "gtk4/src/lib.rs", "");

    let mut a_core_deps = vec![];
    let mut helper_deps = vec![("glfos-panel-a", "../panels/a/core")];
    if violations {
        // Règle 1 (GTK sous le helper, par un panneau) et règle 2 (panneau → panneau).
        a_core_deps.push(("gtk4", "../../../gtk4"));
        a_core_deps.push(("glfos-panel-b", "../../b/core"));
        // Règle 3 : une crate ui utilisée hors de glfos-registry-views.
        helper_deps.push(("glfos-panel-b-ui", "../panels/b/ui"));
    }
    write(
        &root,
        "helper/Cargo.toml",
        &manifest("glfos-control-center-helper", &helper_deps),
    );
    write(&root, "helper/src/lib.rs", "");
    write(
        &root,
        "panels/a/core/Cargo.toml",
        &manifest("glfos-panel-a", &a_core_deps),
    );
    write(&root, "panels/a/core/src/lib.rs", "");
    write(
        &root,
        "panels/a/ui/Cargo.toml",
        &manifest(
            "glfos-panel-a-ui",
            &[("glfos-panel-a", "../core"), ("gtk4", "../../../gtk4")],
        ),
    );
    write(&root, "panels/a/ui/src/lib.rs", "");

    // Panneau b : deux fonctionnalités, `rules` et `presets`.
    write(
        &root,
        "panels/b/core/Cargo.toml",
        &manifest("glfos-panel-b", &[]),
    );
    write(&root, "panels/b/core/clippy.toml", CLIPPY);
    write(
        &root,
        "panels/b/core/src/lib.rs",
        "pub mod presets;\npub mod rules;\npub mod shared;\n",
    );
    write(
        &root,
        "panels/b/core/src/shared/mod.rs",
        "pub struct Common;\n",
    );
    write(
        &root,
        "panels/b/core/src/rules/mod.rs",
        "pub mod domain;\npub mod infrastructure;\n",
    );
    write(
        &root,
        "panels/b/core/src/rules/infrastructure/mod.rs",
        "pub struct Adapter;\n",
    );
    let rules_domain = if violations {
        // Règle 5 : E/S et adaptateur dans le domaine.
        "use std::fs;\npub struct Rule;\npub fn read() -> usize { fs::read(\"/x\").map(|b| b.len()).unwrap_or(0) }\npub fn adapter() -> super::infrastructure::Adapter { super::infrastructure::Adapter }\n"
    } else {
        // Les commentaires et chaînes ne comptent pas : std::fs, std::process.
        "// Pas de std::fs ici.\npub struct Rule;\npub const DOC: &str = \"std::process::Command\";\npub fn common() -> crate::shared::Common { crate::shared::Common }\n"
    };
    write(&root, "panels/b/core/src/rules/domain/mod.rs", rules_domain);
    write(
        &root,
        "panels/b/core/src/presets/mod.rs",
        "pub mod domain;\n",
    );
    let presets_domain = if violations {
        // Règle 4 : une fonctionnalité utilise les internes d'une autre.
        "use crate::rules::domain::Rule;\npub fn f(_: Rule) {}\n"
    } else {
        "pub fn f() {}\n"
    };
    write(
        &root,
        "panels/b/core/src/presets/domain/mod.rs",
        presets_domain,
    );
    write(
        &root,
        "panels/b/ui/Cargo.toml",
        &manifest(
            "glfos-panel-b-ui",
            &[("glfos-panel-b", "../core"), ("gtk4", "../../../gtk4")],
        ),
    );
    write(
        &root,
        "panels/b/ui/src/lib.rs",
        "mod presets;\nmod rules;\n",
    );
    write(
        &root,
        "panels/b/ui/src/rules.rs",
        "use glfos_panel_b::rules::domain::Rule;\n",
    );
    let ui_presets = if violations {
        "use glfos_panel_b::rules::domain::Rule;\n"
    } else {
        "use glfos_panel_b::presets::domain::f;\n"
    };
    write(&root, "panels/b/ui/src/presets.rs", ui_presets);
    root
}

#[test]
fn clean_workspace_passes() {
    let root = workspace("clean", false);
    let report = check(&root).unwrap();
    assert!(report.errors.is_empty(), "{:#?}", report.errors);
    assert!(report.warnings.is_empty(), "{:#?}", report.warnings);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn every_violation_is_reported() {
    let root = workspace("violations", true);
    let report = check(&root).unwrap();
    let errors = report.errors.join("\n---\n");
    let expected = [
        "glfos-control-center-helper must not depend on GTK, but does: glfos-control-center-helper → glfos-panel-b-ui.",
        "glfos-panel-a must not depend on GTK",
        "panel `a` (glfos-panel-a) depends on panel `b` (glfos-panel-b)",
        "glfos-control-center-helper depends on the ui crate glfos-panel-b-ui",
        "panels/b/core/src/presets/domain/mod.rs:1: feature `presets` uses `crate::rules::domain::Rule`",
        "panels/b/ui/src/presets.rs:1: feature `presets` uses `glfos_panel_b::rules::domain::Rule`",
        "panels/b/core/src/rules/domain/mod.rs:1: the domain of feature `rules` uses `std::fs` (file system)",
        "panels/b/core/src/rules/domain/mod.rs:4: the domain of feature `rules` uses `super::infrastructure::Adapter`, an adapter",
    ];
    for e in expected {
        assert!(errors.contains(e), "missing {e:?} in:\n{errors}");
    }
    assert_eq!(report.errors.len(), expected.len(), "{errors}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_clippy_toml_is_a_warning() {
    let root = workspace("clippy", false);
    std::fs::remove_file(root.join("panels/b/core/clippy.toml")).unwrap();
    let report = check(&root).unwrap();
    assert!(report.errors.is_empty(), "{:#?}", report.errors);
    assert_eq!(report.warnings.len(), 1);
    assert!(report.warnings[0].contains("panels/b/core/clippy.toml is missing"));

    write(
        &root,
        "panels/b/core/clippy.toml",
        "allow-unwrap-in-tests = true\n",
    );
    let report = check(&root).unwrap();
    assert_eq!(report.errors.len(), 3, "{:#?}", report.errors);
    std::fs::remove_dir_all(root).unwrap();
}
