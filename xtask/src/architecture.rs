//! `cargo xtask check-architecture` : garde-fous de §4.7 et §4.8.
//!
//! Règles sur le graphe de dépendances (`cargo metadata`) :
//! 1. aucune crate sans GTK (`core`, `panel-api`, `nix`, `system`,
//!    `customized`, `registry`, `helper`, `panels/*/core`) ne dépend de GTK,
//!    directement ou non ;
//! 2. un panneau ne dépend d'aucun autre panneau ;
//! 3. seule `glfos-registry-views` dépend des crates `ui` des panneaux.
//!
//! Règles sur les sources des panneaux :
//! 4. une fonctionnalité n'utilise pas les internes d'une autre ;
//! 5. `src/<fonctionnalité>/domain/` n'importe ni `std::fs`, ni
//!    `std::process`, ni `std::net`, ni un adaptateur, et ne lève pas
//!    l'interdiction de `clippy.toml` ;
//! 6. la crate `core` d'un panneau a un `clippy.toml` qui interdit les E/S
//!    (`disallowed-methods`, `disallowed-types`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::rust_source::{paths, PathRef};
use crate::util::{ident, rel, Result};

/// Crates GTK (en plus des crates `ui` des panneaux).
pub const GTK_CRATES: &[&str] = &[
    "gtk4",
    "gtk4-sys",
    "gdk4",
    "gdk4-sys",
    "libadwaita",
    "libadwaita-sys",
    "glfos-panel-view",
    "glfos-registry-views",
    "glfos-ui-kit",
];

/// Crates qui ne doivent jamais dépendre de GTK (en plus des `core` des
/// panneaux) : le helper root et tout ce qu'il charge (§4.2, §5.2).
pub const NO_GTK_CRATES: &[&str] = &[
    "glfos-core",
    "glfos-panel-api",
    "glfos-nix",
    "glfos-system",
    "glfos-customized",
    "glfos-registry",
    "glfos-control-center-helper",
];

/// Seule crate autorisée à dépendre des crates `ui` (§4.7).
pub const UI_CONSUMER: &str = "glfos-registry-views";

/// Rôle d'une crate de panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// `panels/<id>/core`.
    Core,
    /// `panels/<id>/ui`.
    Ui,
}

/// Une crate du graphe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Nom Cargo.
    pub name: String,
    /// Panneau et rôle, si la crate est sous `panels/<id>/{core,ui}`.
    pub panel: Option<(String, Side)>,
}

/// Nature d'une dépendance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `[dependencies]`.
    Normal,
    /// `[build-dependencies]`.
    Build,
    /// `[dev-dependencies]`.
    Dev,
}

/// Graphe des crates : identifiant → crate, et arêtes.
#[derive(Debug, Default, Clone)]
pub struct Graph {
    /// Crates, par identifiant Cargo.
    pub packages: BTreeMap<String, Package>,
    /// Dépendances, par identifiant.
    pub deps: BTreeMap<String, Vec<(String, Kind)>>,
}

impl Graph {
    /// Lit `cargo metadata` (toutes les features : une feature optionnelle
    /// qui tirerait GTK est aussi une violation).
    pub fn from_metadata(root: &Path) -> Result<Self> {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let out = Command::new(cargo)
            .current_dir(root)
            .args(["metadata", "--format-version", "1", "--all-features"])
            .output()
            .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "cargo metadata failed:\n{}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let json: Value = serde_json::from_slice(&out.stdout)
            .map_err(|e| format!("cannot parse cargo metadata: {e}"))?;
        Self::from_json(root, &json)
    }

    /// Construit le graphe à partir de la sortie JSON de `cargo metadata`.
    pub fn from_json(root: &Path, json: &Value) -> Result<Self> {
        let mut graph = Graph::default();
        let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        for p in json["packages"].as_array().into_iter().flatten() {
            let id = p["id"].as_str().unwrap_or_default().to_owned();
            let name = p["name"].as_str().unwrap_or_default().to_owned();
            let manifest = PathBuf::from(p["manifest_path"].as_str().unwrap_or_default());
            let panel = manifest
                .parent()
                .and_then(|dir| dir.strip_prefix(&root).ok())
                .and_then(panel_of);
            graph.packages.insert(id, Package { name, panel });
        }
        let nodes = json["resolve"]["nodes"]
            .as_array()
            .ok_or("cargo metadata has no resolve graph")?;
        for node in nodes {
            let id = node["id"].as_str().unwrap_or_default().to_owned();
            let mut edges = Vec::new();
            for dep in node["deps"].as_array().into_iter().flatten() {
                let dep_id = dep["pkg"].as_str().unwrap_or_default().to_owned();
                for kind in dep["dep_kinds"].as_array().into_iter().flatten() {
                    let kind = match kind["kind"].as_str() {
                        Some("dev") => Kind::Dev,
                        Some("build") => Kind::Build,
                        _ => Kind::Normal,
                    };
                    if !edges.contains(&(dep_id.clone(), kind)) {
                        edges.push((dep_id.clone(), kind));
                    }
                }
            }
            graph.deps.insert(id, edges);
        }
        Ok(graph)
    }

    fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.packages.get(id).map_or(id, |p| p.name.as_str())
    }

    fn is_gtk(&self, id: &str) -> bool {
        self.packages.get(id).is_some_and(|p| {
            GTK_CRATES.contains(&p.name.as_str()) || matches!(p.panel, Some((_, Side::Ui)))
        })
    }

    fn must_not_use_gtk(&self, id: &str) -> bool {
        self.packages.get(id).is_some_and(|p| {
            NO_GTK_CRATES.contains(&p.name.as_str()) || matches!(p.panel, Some((_, Side::Core)))
        })
    }

    /// Chemin le plus court de `from` vers une crate GTK, par les
    /// dépendances normales et de build.
    fn path_to_gtk(&self, from: &str) -> Option<Vec<String>> {
        let mut parent: BTreeMap<&str, &str> = BTreeMap::new();
        let mut queue = VecDeque::from([from]);
        let mut seen = BTreeSet::from([from]);
        while let Some(id) = queue.pop_front() {
            if id != from && self.is_gtk(id) {
                let mut chain = vec![self.name(id).to_owned()];
                let mut cur = id;
                while let Some(&p) = parent.get(cur) {
                    chain.push(self.name(p).to_owned());
                    cur = p;
                }
                chain.reverse();
                return Some(chain);
            }
            for (dep, kind) in self.deps.get(id).into_iter().flatten() {
                if *kind != Kind::Dev && seen.insert(dep.as_str()) {
                    parent.insert(dep.as_str(), id);
                    queue.push_back(dep.as_str());
                }
            }
        }
        None
    }
}

/// `panels/<id>/core` → `(id, Core)`.
fn panel_of(dir: &Path) -> Option<(String, Side)> {
    let parts: Vec<_> = dir.iter().map(|c| c.to_string_lossy()).collect();
    match parts.as_slice() {
        [panels, id, side] if panels == "panels" => match side.as_ref() {
            "core" => Some((id.to_string(), Side::Core)),
            "ui" => Some((id.to_string(), Side::Ui)),
            _ => None,
        },
        _ => None,
    }
}

/// Résultat d'une vérification.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// Violations : la commande échoue.
    pub errors: Vec<String>,
    /// Avertissements : signalés, sans échec.
    pub warnings: Vec<String>,
}

/// Règles 1 à 3, sur le graphe.
pub fn check_graph(graph: &Graph, report: &mut Report) {
    for (id, package) in &graph.packages {
        if graph.must_not_use_gtk(id) {
            if let Some(chain) = graph.path_to_gtk(id) {
                report.errors.push(format!(
                    "{} must not depend on GTK, but does: {}.\n  \
                     Fix: move the GTK code to a `ui` crate (or a crate of crates/ that the \
                     helper does not load); a GTK feature is not enough, Cargo unifies features \
                     (spec §4.2, §4.7).",
                    package.name,
                    chain.join(" → ")
                ));
            }
        }
        for (dep, _) in graph.deps.get(id).into_iter().flatten() {
            let Some(target) = graph.packages.get(dep) else {
                continue;
            };
            if let (Some((from, _)), Some((to, _))) = (&package.panel, &target.panel) {
                if from != to {
                    report.errors.push(format!(
                        "panel `{from}` ({}) depends on panel `{to}` ({}).\n  \
                         Fix: a panel never depends on another panel; move what they share \
                         to a crate of crates/ (spec §4.7).",
                        package.name, target.name
                    ));
                    continue;
                }
            }
            if matches!(target.panel, Some((_, Side::Ui))) && package.name != UI_CONSUMER {
                let same_panel = matches!(
                    (&package.panel, &target.panel),
                    (Some((a, _)), Some((b, _))) if a == b
                );
                if !same_panel {
                    report.errors.push(format!(
                        "{} depends on the ui crate {}.\n  \
                         Fix: only {UI_CONSUMER} may depend on panel ui crates; use \
                         glfos_registry_views::views() (spec §4.7).",
                        package.name, target.name
                    ));
                }
            }
        }
    }
}

/// Fichiers `.rs` d'un dossier, récursivement, triés.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Module d'un fichier de `src/` : `general/domain/mod.rs` → `[general, domain]`.
fn module_path(src: &Path, file: &Path) -> Vec<String> {
    let rel = file.strip_prefix(src).unwrap_or(file);
    let mut parts: Vec<String> = rel
        .iter()
        .map(|c| c.to_string_lossy().into_owned())
        .collect();
    if let Some(last) = parts.pop() {
        let stem = last.trim_end_matches(".rs");
        if stem != "mod" && stem != "lib" && stem != "main" {
            parts.push(stem.to_owned());
        }
    }
    parts
}

/// Fonctionnalités d'un panneau : dossiers de `core/src` qui ont un `domain/`.
pub fn features_of(core_src: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(core_src)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("domain").is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// Chemin résolu depuis la racine d'une crate. `None` : chemin externe
/// (autre crate, `std`…). `Some((core, segments))` : `core` vrai si le
/// chemin vise la crate `core` du panneau (depuis la crate `ui`).
fn resolve(
    path: &PathRef,
    module: &[String],
    own_core: &str,
    in_ui: bool,
) -> Option<(bool, Vec<String>)> {
    let mut current: Vec<String> = module.to_vec();
    current.extend(path.inline_modules.iter().cloned());
    let segs = &path.segments;
    let first = segs.first()?.as_str();
    match first {
        "crate" => Some((!in_ui, segs[1..].to_vec())),
        "self" => {
            current.extend(segs[1..].iter().cloned());
            Some((!in_ui, current))
        }
        "super" => {
            let mut rest = segs.as_slice();
            while rest.first().map(String::as_str) == Some("super") {
                current.pop();
                rest = &rest[1..];
            }
            current.extend(rest.iter().cloned());
            Some((!in_ui, current))
        }
        name if name == own_core => Some((true, segs[1..].to_vec())),
        _ => None,
    }
}

/// Règles 4 à 6, sur les sources de `panels/<id>/`.
pub fn check_panel_sources(root: &Path, panel_dir: &Path, report: &mut Report) {
    let id = panel_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let own_core = format!("glfos_panel_{}", ident(&id));
    let core_src = panel_dir.join("core/src");
    let features = features_of(&core_src);
    if features.is_empty() {
        return;
    }

    for (src, in_ui) in [(core_src.clone(), false), (panel_dir.join("ui/src"), true)] {
        for file in rust_files(&src) {
            let module = module_path(&src, &file);
            let Some(feature) = module.first().filter(|m| features.contains(m)) else {
                continue;
            };
            let in_domain = !in_ui && module.get(1).map(String::as_str) == Some("domain");
            let Ok(source) = std::fs::read_to_string(&file) else {
                report
                    .errors
                    .push(format!("cannot read {}", rel(root, &file)));
                continue;
            };
            let where_ = |p: &PathRef| format!("{}:{}", rel(root, &file), p.line);
            for p in paths(&source) {
                let shown = p.segments.join("::");
                if let Some((_, abs)) = resolve(&p, &module, &own_core, in_ui) {
                    if let Some(other) = abs
                        .first()
                        .filter(|f| *f != feature && features.contains(f))
                    {
                        report.errors.push(format!(
                            "{}: feature `{feature}` uses `{shown}`, an internal of feature \
                             `{other}`.\n  Fix: move what both need to `shared/` in the panel \
                             (or to crates/ if other panels need it too); lib.rs assembles the \
                             features (spec §4.8).",
                            where_(&p)
                        ));
                    }
                    if in_domain && abs.iter().any(|s| s == "infrastructure") {
                        report.errors.push(format!(
                            "{}: the domain of feature `{feature}` uses `{shown}`, an adapter.\n  \
                             Fix: declare a trait (port) in domain/ and implement it in \
                             infrastructure/; the backend wires them (spec §4.1, §4.7).",
                            where_(&p)
                        ));
                    }
                }
                if in_domain {
                    if let Some(reason) = forbidden_in_domain(&p.segments) {
                        report.errors.push(format!(
                            "{}: the domain of feature `{feature}` uses `{shown}` ({reason}).\n  \
                             Fix: domain/ does no I/O; go through a port (glfos_core::contract or \
                             a trait of domain/) implemented in infrastructure/ (spec §4.7).",
                            where_(&p)
                        ));
                    }
                }
            }
        }
    }

    // Règle 6 : clippy.toml de la crate core.
    let clippy = panel_dir.join("core/clippy.toml");
    match std::fs::read_to_string(&clippy) {
        Err(_) => report.warnings.push(format!(
            "{} is missing: clippy does not enforce the I/O ban of domain/ in panel `{id}`.\n  \
             Fix: copy xtask/templates/panel/core/clippy.toml (written by cargo xtask new-panel).",
            rel(root, &clippy)
        )),
        Ok(text) => {
            for key in [
                "disallowed-methods",
                "disallowed-types",
                "allow-unwrap-in-tests",
                "allow-expect-in-tests",
            ] {
                if !text.lines().any(|l| l.trim_start().starts_with(key)) {
                    report.errors.push(format!(
                        "{} has no `{key}`.\n  Fix: start again from \
                         xtask/templates/panel/core/clippy.toml (spec §4.7).",
                        rel(root, &clippy)
                    ));
                }
            }
        }
    }

    // Une page par fonctionnalité dans la crate ui (§4.8) : signalé seulement.
    let ui_src = panel_dir.join("ui/src");
    for feature in &features {
        if ui_src.is_dir()
            && !ui_src.join(feature).is_dir()
            && !ui_src.join(format!("{feature}.rs")).is_file()
        {
            report.warnings.push(format!(
                "panel `{id}`: feature `{feature}` has no module in ui/src/ (expected \
                 ui/src/{feature}/ or ui/src/{feature}.rs, spec §4.8)"
            ));
        }
    }
}

/// Raison pour laquelle un chemin est interdit dans `domain/`.
fn forbidden_in_domain(segments: &[String]) -> Option<&'static str> {
    let s: Vec<&str> = segments.iter().map(String::as_str).collect();
    match s.as_slice() {
        ["std", "fs", ..] => Some("file system"),
        ["std", "process", ..] => Some("process"),
        ["std", "net", ..] | ["std", "os", "unix", "net", ..] => Some("network"),
        ["glfos_system", ..] => Some("system adapters"),
        ["tokio", ..] | ["zbus", ..] | ["reqwest", ..] => Some("I/O runtime"),
        ["clippy", "disallowed_methods" | "disallowed_types"] => {
            Some("lifting the clippy.toml I/O ban")
        }
        _ => None,
    }
}

/// Toutes les règles, sur le dépôt `root`.
pub fn check(root: &Path) -> Result<Report> {
    let mut report = Report::default();
    let graph = Graph::from_metadata(root)?;
    check_graph(&graph, &mut report);
    let mut panels: Vec<PathBuf> = std::fs::read_dir(root.join("panels"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    panels.sort();
    for panel in panels {
        check_panel_sources(root, &panel, &mut report);
    }
    // Deux chemins fautifs sur une même ligne : un seul message.
    let mut seen = BTreeSet::new();
    report.errors.retain(|e| seen.insert(e.clone()));
    Ok(report)
}

/// Mise en forme du rapport.
pub fn render(report: &Report) -> String {
    let mut out = String::new();
    for w in &report.warnings {
        let _ = writeln!(out, "warning: {w}");
    }
    for e in &report.errors {
        let _ = writeln!(out, "error: {e}");
    }
    let _ = writeln!(
        out,
        "check-architecture: {} error(s), {} warning(s)",
        report.errors.len(),
        report.warnings.len()
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(packages: &[(&str, Option<(&str, Side)>)], deps: &[(&str, &str, Kind)]) -> Graph {
        let mut g = Graph::default();
        for (name, panel) in packages {
            g.packages.insert(
                (*name).to_owned(),
                Package {
                    name: (*name).to_owned(),
                    panel: panel.map(|(id, side)| (id.to_owned(), side)),
                },
            );
            g.deps.insert((*name).to_owned(), vec![]);
        }
        for (from, to, kind) in deps {
            g.deps
                .get_mut(*from)
                .unwrap()
                .push(((*to).to_owned(), *kind));
        }
        g
    }

    fn errors(g: &Graph) -> Vec<String> {
        let mut r = Report::default();
        check_graph(g, &mut r);
        r.errors
    }

    const BASE: &[(&str, Option<(&str, Side)>)] = &[
        ("gtk4", None),
        ("glfos-panel-api", None),
        ("glfos-panel-view", None),
        ("glfos-registry", None),
        ("glfos-registry-views", None),
        ("glfos-control-center-helper", None),
        ("glfos-control-center", None),
        ("glfos-panel-a", Some(("a", Side::Core))),
        ("glfos-panel-a-ui", Some(("a", Side::Ui))),
        ("glfos-panel-b", Some(("b", Side::Core))),
    ];

    const GOOD: &[(&str, &str, Kind)] = &[
        ("glfos-panel-view", "gtk4", Kind::Normal),
        ("glfos-panel-a", "glfos-panel-api", Kind::Normal),
        ("glfos-panel-a-ui", "glfos-panel-a", Kind::Normal),
        ("glfos-panel-a-ui", "glfos-panel-view", Kind::Normal),
        ("glfos-registry", "glfos-panel-a", Kind::Normal),
        ("glfos-registry-views", "glfos-panel-a-ui", Kind::Normal),
        (
            "glfos-control-center-helper",
            "glfos-registry",
            Kind::Normal,
        ),
        ("glfos-control-center", "glfos-registry-views", Kind::Normal),
    ];

    #[test]
    fn clean_graph_passes() {
        assert!(errors(&graph(BASE, GOOD)).is_empty());
    }

    #[test]
    fn transitive_gtk_under_the_helper_fails() {
        let mut deps = GOOD.to_vec();
        deps.push(("glfos-panel-b", "glfos-panel-view", Kind::Normal));
        deps.push(("glfos-registry", "glfos-panel-b", Kind::Normal));
        let errs = errors(&graph(BASE, &deps));
        assert!(
            errs.iter().any(|e| e
                .starts_with("glfos-control-center-helper must not depend on GTK")
                && e.contains("glfos-registry → glfos-panel-b → glfos-panel-view")),
            "{errs:#?}"
        );
        assert!(errs.iter().any(|e| e.starts_with("glfos-panel-b must not")));
    }

    #[test]
    fn dev_dependencies_do_not_count_for_gtk() {
        let mut deps = GOOD.to_vec();
        deps.push(("glfos-panel-b", "gtk4", Kind::Dev));
        assert!(errors(&graph(BASE, &deps)).is_empty());
    }

    #[test]
    fn panel_to_panel_fails() {
        let mut deps = GOOD.to_vec();
        deps.push(("glfos-panel-b", "glfos-panel-a", Kind::Dev));
        let errs = errors(&graph(BASE, &deps));
        assert_eq!(errs.len(), 1, "{errs:#?}");
        assert!(errs[0].contains("panel `b` (glfos-panel-b) depends on panel `a`"));
    }

    #[test]
    fn ui_crate_outside_registry_views_fails() {
        let mut deps = GOOD.to_vec();
        deps.push(("glfos-control-center", "glfos-panel-a-ui", Kind::Normal));
        let errs = errors(&graph(BASE, &deps));
        assert_eq!(errs.len(), 1, "{errs:#?}");
        assert!(errs[0].contains("glfos-control-center depends on the ui crate glfos-panel-a-ui"));
    }

    #[test]
    fn panel_paths() {
        assert_eq!(
            panel_of(Path::new("panels/network-shares/ui")),
            Some(("network-shares".into(), Side::Ui))
        );
        assert_eq!(panel_of(Path::new("crates/core")), None);
        assert_eq!(panel_of(Path::new("panels/a/core/x")), None);
    }

    #[test]
    fn domain_rules() {
        let s = |p: &str| p.split("::").map(str::to_owned).collect::<Vec<_>>();
        assert!(forbidden_in_domain(&s("std::fs::read")).is_some());
        assert!(forbidden_in_domain(&s("std::process::Command")).is_some());
        assert!(forbidden_in_domain(&s("clippy::disallowed_methods")).is_some());
        assert!(forbidden_in_domain(&s("std::collections::BTreeMap")).is_none());
        assert!(forbidden_in_domain(&s("glfos_panel_api::ValidationError")).is_none());
    }

    #[test]
    fn module_paths_and_resolution() {
        let src = Path::new("/p/core/src");
        assert_eq!(
            module_path(src, Path::new("/p/core/src/rules/domain/mod.rs")),
            vec!["rules", "domain"]
        );
        assert_eq!(
            module_path(src, Path::new("/p/core/src/rules/domain/entity.rs")),
            vec!["rules", "domain", "entity"]
        );
        assert!(module_path(src, Path::new("/p/core/src/lib.rs")).is_empty());

        let module = vec!["rules".to_owned(), "domain".to_owned()];
        let p = |s: &str| PathRef {
            segments: s.split("::").map(str::to_owned).collect(),
            line: 1,
            inline_modules: vec![],
        };
        assert_eq!(
            resolve(
                &p("super::super::presets::X"),
                &module,
                "glfos_panel_fw",
                false
            ),
            Some((true, vec!["presets".into(), "X".into()]))
        );
        assert_eq!(
            resolve(
                &p("glfos_panel_fw::presets::X"),
                &module,
                "glfos_panel_fw",
                true
            ),
            Some((true, vec!["presets".into(), "X".into()]))
        );
        assert_eq!(
            resolve(&p("crate::FeatureGroup"), &module, "glfos_panel_fw", true),
            Some((false, vec!["FeatureGroup".into()]))
        );
        assert_eq!(
            resolve(&p("std::fs"), &module, "glfos_panel_fw", false),
            None
        );
    }
}
