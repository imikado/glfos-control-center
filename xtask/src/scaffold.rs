//! `cargo xtask new-panel` et `cargo xtask new-feature` (spec §4.7, §4.8).
//!
//! Les deux commandes calculent d'abord tout ce qu'elles vont écrire, refusent
//! d'écraser un fichier existant différent (sauf les squelettes provisoires
//! de la vague 0, reconnus à leur marqueur), puis écrivent. Relancées, elles
//! ne changent rien : elles sont idempotentes.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::util::{
    after_last_item, camel, ident, is_valid_panel_id, join_lines, lines_of, read, render, title,
    toml_section, Plan, Result,
};

/// Groupes de la barre latérale (`PanelGroup::as_str`).
pub const GROUPS: &[(&str, &str)] = &[
    ("system", "System"),
    ("network", "Network"),
    ("hardware", "Hardware"),
];

/// Nom de la première fonctionnalité d'un panneau généré. La spec (§4.7) dit
/// `main/`, refusé par le lint `special_module_name` et pris pour un binaire
/// dans une crate `ui` : `global/`, décision de l'utilisateur (Q3 de STATE.md).
pub const FIRST_FEATURE: &str = "global";

/// Marqueur des squelettes posés à la vague 0 (remplacés par `new-panel`).
const SKELETON_MARKER: &str = "Squelette posé par IMPL-00";

/// Noms de modules réservés dans un panneau (§4.2, §4.8).
const RESERVED_FEATURES: &[&str] = &[
    "files",
    "nix",
    "shared",
    "tests",
    "privileged",
    "migration",
    "domain",
    "infrastructure",
    "lib",
    "main",
    "mod",
    "self",
    "super",
    "crate",
    "type",
    "fn",
    "use",
    "pub",
    "struct",
    "enum",
    "impl",
    "trait",
    "match",
    "loop",
    "move",
    "ref",
    "static",
    "const",
    "async",
    "await",
    "dyn",
    "box",
    "gen",
    "where",
    "in",
    "for",
    "if",
    "else",
    "while",
    "return",
    "break",
    "continue",
    "let",
    "true",
    "false",
    "extern",
    "unsafe",
    "macro",
    "try",
    "yield",
    "abstract",
    "become",
    "do",
    "final",
    "override",
    "priv",
    "typeof",
    "unsized",
    "virtual",
];

mod templates {
    pub const CORE_CARGO: &str = include_str!("../templates/panel/core/Cargo.toml");
    pub const CORE_CLIPPY: &str = include_str!("../templates/panel/core/clippy.toml");
    pub const CORE_LIB: &str = include_str!("../templates/panel/core/src/lib.rs");
    pub const CORE_TESTS: &str = include_str!("../templates/panel/core/src/tests.rs");
    pub const CORE_FILES: &str = include_str!("../templates/panel/core/src/files.rs");
    pub const CORE_NIX: &str = include_str!("../templates/panel/core/src/nix/mod.rs");
    pub const UI_CARGO: &str = include_str!("../templates/panel/ui/Cargo.toml");
    pub const UI_LIB: &str = include_str!("../templates/panel/ui/src/lib.rs");
    pub const DATA_DESKTOP: &str = include_str!("../templates/panel/data/panel.desktop");
    pub const README: &str = include_str!("../templates/panel/README.md");
    pub const FEATURE_CORE: &str = include_str!("../templates/feature/core/mod.rs");
    pub const FEATURE_DOMAIN: &str = include_str!("../templates/feature/core/domain/mod.rs");
    pub const FEATURE_INFRA: &str = include_str!("../templates/feature/core/infrastructure/mod.rs");
    pub const FEATURE_UI: &str = include_str!("../templates/feature/ui/mod.rs");
}

/// Noms dérivés d'un identifiant de panneau.
struct PanelNames {
    id: String,
    ident: String,
    camel: String,
    title: String,
}

impl PanelNames {
    fn new(id: &str) -> Result<Self> {
        if !is_valid_panel_id(id) {
            return Err(format!(
                "invalid panel id {id:?}: expected [a-z][a-z0-9-]* without trailing or double dash \
                 (example: network-shares)"
            ));
        }
        Ok(PanelNames {
            id: id.to_owned(),
            ident: ident(id),
            camel: camel(id),
            title: title(id),
        })
    }

    fn vars<'a>(&'a self, group: &'a str, group_variant: &'a str) -> Vec<(&'a str, &'a str)> {
        vec![
            ("id", &self.id),
            ("ident", &self.ident),
            ("Camel", &self.camel),
            ("title", &self.title),
            ("group", group),
            ("Group", group_variant),
        ]
    }
}

/// Noms dérivés d'un nom de fonctionnalité.
struct FeatureNames {
    module: String,
    camel: String,
    title: String,
}

impl FeatureNames {
    fn new(name: &str) -> Result<Self> {
        let valid = matches!(name.chars().next(), Some('a'..='z'))
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
            && !name.ends_with(['-', '_']);
        if !valid {
            return Err(format!(
                "invalid feature name {name:?}: expected [a-z][a-z0-9_-]* (example: system-info)"
            ));
        }
        let module = ident(name);
        if RESERVED_FEATURES.contains(&module.as_str()) {
            return Err(format!(
                "feature name {name:?} is reserved in a panel (modules files, nix, shared, \
                 privileged, migration, tests, or a Rust keyword): choose another name"
            ));
        }
        Ok(FeatureNames {
            camel: camel(&module),
            title: title(&module),
            module,
        })
    }
}

/// Formate du Rust en mémoire avec `rustfmt` (s'il est là) : le code généré
/// passe `cargo fmt --check`, et la comparaison avec le disque reste exacte.
fn rustfmt(source: String) -> String {
    let child = Command::new("rustfmt")
        .args(["--edition", "2021", "--emit", "stdout", "--quiet"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return source;
    };
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(source.as_bytes()).is_err() {
            return source;
        }
    }
    match child.wait_with_output() {
        Ok(out) if out.status.success() && !out.stdout.is_empty() => {
            String::from_utf8(out.stdout).unwrap_or(source)
        }
        _ => source,
    }
}

/// Le dossier d'une crate ne contient que le squelette de la vague 0.
fn is_skeleton(crate_dir: &Path) -> bool {
    let src = crate_dir.join("src");
    let Ok(entries) = std::fs::read_dir(&src) else {
        return false;
    };
    let names: Vec<_> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names == ["lib.rs"]
        && std::fs::read_to_string(src.join("lib.rs")).is_ok_and(|t| t.contains(SKELETON_MARKER))
}

/// Une ligne de déclaration de module (`mod x;`, `pub mod x;`…) : son nom.
fn module_decl(line: &str) -> Option<&str> {
    let rest = line
        .strip_prefix("pub mod ")
        .or_else(|| line.strip_prefix("pub(crate) mod "))
        .or_else(|| line.strip_prefix("mod "))?;
    let name = rest.strip_suffix(';')?;
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
        .then_some(name)
}

/// Déclare `decl` (`pub mod x;`) dans le premier bloc de modules du fichier,
/// à sa place alphabétique (`rustfmt` trie les modules), ou crée le bloc
/// avant le premier `use`.
fn declare_module(lines: &mut Vec<String>, name: &str, decl: &str) -> Result<()> {
    let first_use = lines.iter().position(|l| l.starts_with("use "));
    let limit = first_use.unwrap_or(lines.len());
    if lines[..limit].iter().any(|l| module_decl(l) == Some(name)) {
        return Ok(());
    }
    if let Some(start) = lines[..limit].iter().position(|l| module_decl(l).is_some()) {
        let mut at = start;
        while at < lines.len() {
            match module_decl(&lines[at]) {
                Some(existing) if existing < name => at += 1,
                _ => break,
            }
        }
        lines.insert(at, decl.to_owned());
        return Ok(());
    }
    let at = first_use.ok_or("no `use` line to place the module declaration before")?;
    lines.insert(at, String::new());
    lines.insert(at, decl.to_owned());
    Ok(())
}

/// Insère `item` juste avant la ligne marqueur (même indentation), sauf si
/// une ligne identique existe déjà.
fn insert_before_marker(
    lines: &mut Vec<String>,
    marker: &str,
    item: &[String],
    file: &str,
) -> Result<()> {
    let at = lines
        .iter()
        .position(|l| l.trim_start().starts_with(marker))
        .ok_or_else(|| {
            format!(
                "marker `{marker}` not found in {file}: this panel was not generated by \
                 `cargo xtask new-panel`; add the feature by hand, following panels/demo"
            )
        })?;
    let indent: String = lines[at]
        .chars()
        .take_while(|c| c.is_whitespace())
        .collect();
    let last = item.last().map(|s| s.trim()).unwrap_or_default();
    if lines[..at].iter().any(|l| l.trim() == last) {
        return Ok(());
    }
    for (i, line) in item.iter().enumerate() {
        lines.insert(at + i, format!("{indent}{line}"));
    }
    Ok(())
}

/// Ajoute une fonctionnalité aux `lib.rs` d'un panneau (core et ui).
fn add_feature_to_libs(core_lib: &str, ui_lib: &str, f: &FeatureNames) -> Result<(String, String)> {
    let m = &f.module;
    let mut core = lines_of(core_lib);
    // Vérifie tous les marqueurs avant de modifier quoi que ce soit.
    insert_before_marker(
        &mut core,
        "// xtask:fields",
        &[
            format!("/// Fonctionnalité `{m}`."),
            format!("pub {m}: {m}::{},", f.camel),
        ],
        "core/src/lib.rs",
    )?;
    insert_before_marker(
        &mut core,
        "// xtask:all-mut",
        &[format!("&mut self.{m},")],
        "core/src/lib.rs",
    )?;
    insert_before_marker(
        &mut core,
        "// xtask:all (",
        &[format!("&self.{m},")],
        "core/src/lib.rs",
    )?;
    declare_module(&mut core, m, &format!("pub mod {m};"))?;

    let mut ui = lines_of(ui_lib);
    insert_before_marker(
        &mut ui,
        "// xtask:groups",
        &[format!("{m}::group(backend, ctx),")],
        "ui/src/lib.rs",
    )?;
    declare_module(&mut ui, m, &format!("mod {m};"))?;
    Ok((rustfmt(join_lines(&core)), rustfmt(join_lines(&ui))))
}

/// Fichiers propres à une fonctionnalité.
fn feature_files(panel_dir: &Path, p: &PanelNames, f: &FeatureNames) -> Vec<(PathBuf, String)> {
    let vars = [
        ("id", p.id.as_str()),
        ("ident", p.ident.as_str()),
        ("feature", f.module.as_str()),
        ("Feature", f.camel.as_str()),
        ("feature_title", f.title.as_str()),
    ];
    let core = panel_dir.join("core/src").join(&f.module);
    vec![
        (
            core.join("mod.rs"),
            rustfmt(render(templates::FEATURE_CORE, &vars)),
        ),
        (
            core.join("domain/mod.rs"),
            rustfmt(render(templates::FEATURE_DOMAIN, &vars)),
        ),
        (
            core.join("infrastructure/mod.rs"),
            rustfmt(render(templates::FEATURE_INFRA, &vars)),
        ),
        (
            panel_dir.join("ui/src").join(&f.module).join("mod.rs"),
            rustfmt(render(templates::FEATURE_UI, &vars)),
        ),
    ]
}

/// `cargo xtask new-feature <panneau> <fonctionnalité>`.
pub fn new_feature(root: &Path, panel: &str, feature: &str) -> Result<Vec<String>> {
    let p = PanelNames::new(panel)?;
    let f = FeatureNames::new(feature)?;
    let dir = root.join("panels").join(&p.id);
    let core_lib = dir.join("core/src/lib.rs");
    let ui_lib = dir.join("ui/src/lib.rs");
    if !core_lib.exists() || !ui_lib.exists() {
        return Err(format!(
            "panel {panel:?} not found (expected panels/{panel}/core/src/lib.rs and \
             panels/{panel}/ui/src/lib.rs): create it with `cargo xtask new-panel {panel} --group <group>`"
        ));
    }
    let (core, ui) = add_feature_to_libs(&read(&core_lib)?, &read(&ui_lib)?, &f)?;
    let mut plan = Plan::default();
    for (path, content) in feature_files(&dir, &p, &f) {
        plan.add(path, content, false);
    }
    plan.add(core_lib, core, true);
    plan.add(ui_lib, ui, true);
    plan.apply(root)
}

/// `cargo xtask new-panel <id> --group <groupe>`.
pub fn new_panel(root: &Path, id: &str, group: &str) -> Result<Vec<String>> {
    let p = PanelNames::new(id)?;
    let group_variant = GROUPS
        .iter()
        .find(|(g, _)| *g == group)
        .map(|(_, v)| *v)
        .ok_or_else(|| {
            let names: Vec<_> = GROUPS.iter().map(|(g, _)| *g).collect();
            format!(
                "unknown group {group:?}: expected one of {}",
                names.join(", ")
            )
        })?;
    let vars = p.vars(group, group_variant);
    let f = FeatureNames::new(FIRST_FEATURE)?;
    let dir = root.join("panels").join(&p.id);
    let core_skeleton = is_skeleton(&dir.join("core"));
    let ui_skeleton = is_skeleton(&dir.join("ui"));

    let (core_lib, ui_lib) = add_feature_to_libs(
        &render(templates::CORE_LIB, &vars),
        &render(templates::UI_LIB, &vars),
        &f,
    )?;
    let mut plan = Plan::default();
    plan.add(
        dir.join("core/Cargo.toml"),
        render(templates::CORE_CARGO, &vars),
        core_skeleton,
    );
    plan.add(dir.join("core/src/lib.rs"), core_lib, core_skeleton);
    plan.add(
        dir.join("ui/Cargo.toml"),
        render(templates::UI_CARGO, &vars),
        ui_skeleton,
    );
    plan.add(dir.join("ui/src/lib.rs"), ui_lib, ui_skeleton);
    let plain = [
        ("core/clippy.toml", templates::CORE_CLIPPY, false),
        ("core/src/tests.rs", templates::CORE_TESTS, true),
        ("core/src/files.rs", templates::CORE_FILES, true),
        ("core/src/nix/mod.rs", templates::CORE_NIX, true),
        ("data/panel.desktop", templates::DATA_DESKTOP, false),
        ("README.md", templates::README, false),
    ];
    for (path, template, is_rust) in plain {
        let content = render(template, &vars);
        let content = if is_rust { rustfmt(content) } else { content };
        plan.add(dir.join(path), content, false);
    }
    for (path, content) in feature_files(&dir, &p, &f) {
        plan.add(path, content, false);
    }
    for (path, content) in registration(root, &p)? {
        plan.add(path, content, true);
    }
    plan.apply(root)
}

/// Inscription d'un panneau : membres et dépendances du workspace,
/// `crates/registry/src/panels.rs`, features de `glfos-registry` et de
/// `glfos-registry-views` (REQ-IMPL-00-002, point 1).
fn registration(root: &Path, p: &PanelNames) -> Result<Vec<(PathBuf, String)>> {
    let id = &p.id;
    let mut out = Vec::new();

    // Cargo.toml racine.
    let path = root.join("Cargo.toml");
    let mut lines = lines_of(&read(&path)?);
    for member in [format!("panels/{id}/core"), format!("panels/{id}/ui")] {
        let quoted = format!("\"{member}\"");
        if !lines.iter().any(|l| l.contains(&quoted)) {
            let at = lines
                .iter()
                .rposition(|l| l.trim_start().starts_with("\"panels/"))
                .map(|i| i + 1)
                .or_else(|| lines.iter().position(|l| l.trim() == "]"))
                .ok_or("cannot find the workspace members in Cargo.toml")?;
            lines.insert(at, format!("    {quoted},"));
        }
    }
    let (start, end) = toml_section(&lines, "workspace.dependencies")
        .ok_or("no [workspace.dependencies] in Cargo.toml")?;
    let deps = [
        format!("glfos-panel-{id} = {{ path = \"panels/{id}/core\" }}"),
        format!("glfos-panel-{id}-ui = {{ path = \"panels/{id}/ui\" }}"),
    ];
    let mut at = (start..end)
        .rev()
        .find(|&i| lines[i].starts_with("glfos-panel-"))
        .map_or_else(|| after_last_item(&lines, start, end), |i| i + 1);
    for dep in deps {
        let key = dep.split(" =").next().unwrap_or_default().to_owned();
        if !lines[start..end]
            .iter()
            .any(|l| l.split(" =").next() == Some(key.as_str()))
        {
            lines.insert(at, dep);
            at += 1;
        }
    }
    out.push((path, join_lines(&lines)));

    // Features des deux crates du registre.
    for (manifest, feature, dep) in [
        (
            "crates/registry/Cargo.toml",
            format!("{id} = [\"dep:glfos-panel-{id}\"]"),
            format!("glfos-panel-{id} = {{ workspace = true, optional = true }}"),
        ),
        (
            "crates/registry/views/Cargo.toml",
            format!("{id} = [\"glfos-registry/{id}\", \"dep:glfos-panel-{id}-ui\"]"),
            format!("glfos-panel-{id}-ui = {{ workspace = true, optional = true }}"),
        ),
    ] {
        let path = root.join(manifest);
        let text = read(&path)?;
        out.push((path, register_feature(&text, id, &feature, &dep, manifest)?));
    }

    // Ligne du registre.
    let path = root.join("crates/registry/src/panels.rs");
    let mut lines = lines_of(&read(&path)?);
    let ident = &p.ident;
    let entry = format!("{ident} => glfos_panel_{ident}, glfos_panel_{ident}_ui;");
    if !lines.iter().any(|l| l.trim() == entry) {
        let at = lines
            .iter()
            .rposition(|l| l.trim() == "}")
            .ok_or("cannot find the end of glfos_panels! in crates/registry/src/panels.rs")?;
        lines.insert(at, format!("    {entry}"));
        lines.insert(at, format!("    #[cfg(feature = \"{id}\")]"));
    }
    out.push((path, join_lines(&lines)));
    Ok(out)
}

/// Ajoute la feature d'un panneau (déclarée, activée par défaut) et sa
/// dépendance optionnelle à un `Cargo.toml` du registre.
fn register_feature(text: &str, id: &str, feature: &str, dep: &str, file: &str) -> Result<String> {
    let mut lines = lines_of(text);
    let (start, end) =
        toml_section(&lines, "features").ok_or_else(|| format!("no [features] in {file}"))?;
    let key = format!("{id} = ");
    if !lines[start..end].iter().any(|l| l.starts_with(&key)) {
        let at = after_last_item(&lines, start, end);
        lines.insert(at, feature.to_owned());
    }
    let default = (start..end)
        .find(|&i| lines[i].starts_with("default = ["))
        .ok_or_else(|| format!("no `default = [...]` line in [features] of {file}"))?;
    let quoted = format!("\"{id}\"");
    let line = &lines[default];
    let inner = line
        .strip_prefix("default = [")
        .and_then(|r| r.strip_suffix(']'))
        .ok_or_else(|| format!("`default = [...]` must fit on one line in {file}"))?;
    let mut items: Vec<String> = inner
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if !items.contains(&quoted) {
        items.push(quoted);
        lines[default] = format!("default = [{}]", items.join(", "));
    }

    let (start, end) = toml_section(&lines, "dependencies")
        .ok_or_else(|| format!("no [dependencies] in {file}"))?;
    let dep_key = dep.split(" =").next().unwrap_or_default();
    if !lines[start..end]
        .iter()
        .any(|l| l.split(" =").next() == Some(dep_key))
    {
        let at = after_last_item(&lines, start, end);
        lines.insert(at, dep.to_owned());
    }
    Ok(join_lines(&lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_have_no_unknown_placeholder() {
        let p = PanelNames::new("network-shares").unwrap();
        let f = FeatureNames::new("system-info").unwrap();
        let vars = p.vars("network", "Network");
        let (core, ui) = add_feature_to_libs(
            &render(templates::CORE_LIB, &vars),
            &render(templates::UI_LIB, &vars),
            &f,
        )
        .unwrap();
        let mut all = vec![core, ui];
        for t in [
            templates::CORE_CARGO,
            templates::CORE_CLIPPY,
            templates::CORE_TESTS,
            templates::CORE_FILES,
            templates::CORE_NIX,
            templates::UI_CARGO,
            templates::DATA_DESKTOP,
            templates::README,
        ] {
            all.push(render(t, &vars));
        }
        for (_, content) in feature_files(Path::new("/x"), &p, &f) {
            all.push(content);
        }
        for content in all {
            assert!(!content.contains("{{"), "{content}");
        }
    }

    #[test]
    fn first_feature_is_global() {
        // Décision de l'utilisateur (Q3) : ni `main/` (lint special_module_name), ni `general/`.
        assert_eq!(FIRST_FEATURE, "global");
        let p = PanelNames::new("essai").unwrap();
        let f = FeatureNames::new(FIRST_FEATURE).unwrap();
        let vars = p.vars("system", "System");
        let (core, ui) = add_feature_to_libs(
            &render(templates::CORE_LIB, &vars),
            &render(templates::UI_LIB, &vars),
            &f,
        )
        .unwrap();
        assert!(core.contains("pub mod global;"));
        assert!(core.contains("pub global: global::Global,"));
        assert!(ui.contains("mod global;"));
        assert!(ui.contains("global::group(backend, ctx),"));
    }

    #[test]
    fn feature_names() {
        assert_eq!(
            FeatureNames::new("system-info").unwrap().module,
            "system_info"
        );
        assert_eq!(
            FeatureNames::new("system-info").unwrap().camel,
            "SystemInfo"
        );
        assert!(FeatureNames::new("nix").is_err());
        assert!(FeatureNames::new("type").is_err());
        assert!(FeatureNames::new("Rules").is_err());
        assert!(FeatureNames::new("rules-").is_err());
    }

    #[test]
    fn modules_are_declared_in_order_once() {
        let mut lines = lines_of("//! doc\n\npub mod files;\npub mod nix;\n\nuse x;\n");
        declare_module(&mut lines, "global", "pub mod global;").unwrap();
        declare_module(&mut lines, "rules", "pub mod rules;").unwrap();
        declare_module(&mut lines, "global", "pub mod global;").unwrap();
        assert_eq!(
            join_lines(&lines),
            "//! doc\n\npub mod files;\npub mod global;\npub mod nix;\npub mod rules;\n\nuse x;\n"
        );
        let mut lines = lines_of("//! doc\n\nuse x;\n");
        declare_module(&mut lines, "global", "mod global;").unwrap();
        assert_eq!(join_lines(&lines), "//! doc\n\nmod global;\n\nuse x;\n");
    }

    #[test]
    fn features_need_the_markers() {
        let f = FeatureNames::new("rules").unwrap();
        let err = add_feature_to_libs("pub mod x;\nuse y;\n", "use y;\n", &f).unwrap_err();
        assert!(err.contains("xtask:fields"), "{err}");
    }

    #[test]
    fn registry_features_are_added_once() {
        let text = "[package]\nname = \"r\"\n\n[features]\ndefault = [\"demo\"]\n# c\ndemo = [\"dep:glfos-panel-demo\"]\n\n[dependencies]\nglfos-core.workspace = true\nglfos-panel-demo = { workspace = true, optional = true }\n\n[lints]\nworkspace = true\n";
        let feature = "essai = [\"dep:glfos-panel-essai\"]";
        let dep = "glfos-panel-essai = { workspace = true, optional = true }";
        let once = register_feature(text, "essai", feature, dep, "Cargo.toml").unwrap();
        let twice = register_feature(&once, "essai", feature, dep, "Cargo.toml").unwrap();
        assert_eq!(once, twice);
        assert!(once.contains("default = [\"demo\", \"essai\"]\n"));
        assert!(once
            .contains("demo = [\"dep:glfos-panel-demo\"]\nessai = [\"dep:glfos-panel-essai\"]\n"));
        assert!(once.contains(
            "glfos-panel-demo = { workspace = true, optional = true }\nglfos-panel-essai = { workspace = true, optional = true }\n\n[lints]"
        ));
    }
}
