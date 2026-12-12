//! `cargo xtask coverage` : couverture des lignes par crate avec
//! `cargo llvm-cov`, et seuil de §8.2 (80 % pour `core`, `nix`, `panel-api`,
//! le helper et les crates `core` des panneaux ; les autres sans seuil).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::util::{read, Result};

/// Crates du socle soumises au seuil (en plus des `panels/*/core`).
pub const GATED: &[&str] = &[
    "glfos-core",
    "glfos-nix",
    "glfos-panel-api",
    "glfos-control-center-helper",
];

/// Une crate du workspace : nom, dossier, soumise au seuil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crate {
    /// Nom Cargo.
    pub name: String,
    /// Dossier du `Cargo.toml`.
    pub dir: PathBuf,
    /// Soumise au seuil.
    pub gated: bool,
}

/// Crates du workspace (`cargo metadata --no-deps`).
pub fn workspace_crates(root: &Path) -> Result<Vec<Crate>> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .current_dir(root)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let json: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    Ok(json["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let name = p["name"].as_str().unwrap_or_default().to_owned();
            let dir = PathBuf::from(p["manifest_path"].as_str().unwrap_or_default())
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default();
            let panel_core = dir
                .strip_prefix(&root)
                .ok()
                .map(|r| {
                    let parts: Vec<_> = r.iter().map(|c| c.to_string_lossy()).collect();
                    parts.len() == 3 && parts[0] == "panels" && parts[2] == "core"
                })
                .unwrap_or(false);
            let gated = GATED.contains(&name.as_str()) || panel_core;
            Crate { name, dir, gated }
        })
        .collect())
}

/// Lignes (instrumentées, couvertes) par crate, à partir du résumé JSON de
/// `cargo llvm-cov --json --summary-only`. Un fichier va à la crate dont le
/// dossier est le plus long préfixe de son chemin.
pub fn per_crate(summary: &Value, crates: &[Crate]) -> BTreeMap<String, (u64, u64)> {
    let mut out: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for file in summary["data"][0]["files"].as_array().into_iter().flatten() {
        let name = Path::new(file["filename"].as_str().unwrap_or_default());
        let owner = crates
            .iter()
            .filter(|c| name.starts_with(&c.dir))
            .max_by_key(|c| c.dir.as_os_str().len());
        if let Some(owner) = owner {
            let lines = &file["summary"]["lines"];
            let entry = out.entry(owner.name.clone()).or_default();
            entry.0 += lines["count"].as_u64().unwrap_or(0);
            entry.1 += lines["covered"].as_u64().unwrap_or(0);
        }
    }
    out
}

/// Tableau et liste des crates sous le seuil.
pub fn evaluate(
    per_crate: &BTreeMap<String, (u64, u64)>,
    crates: &[Crate],
    threshold: f64,
) -> (String, Vec<String>) {
    let mut table =
        String::from("crate                                      lines   covered      %\n");
    let mut failures = Vec::new();
    let mut sorted: Vec<&Crate> = crates.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    for c in sorted {
        let (count, covered) = per_crate.get(&c.name).copied().unwrap_or((0, 0));
        let percent = if count == 0 {
            100.0
        } else {
            covered as f64 * 100.0 / count as f64
        };
        let gate = if c.gated {
            format!(" (min {threshold:.0} %)")
        } else {
            String::new()
        };
        let _ = writeln!(
            table,
            "{:<40} {count:>7} {covered:>9} {percent:>6.1}{gate}",
            c.name
        );
        if c.gated && count > 0 && percent < threshold {
            failures.push(format!(
                "{}: {percent:.1} % of lines covered, below {threshold:.0} % (spec §8.2)",
                c.name
            ));
        }
    }
    (table, failures)
}

/// Lance `cargo llvm-cov` sur le workspace et applique le seuil.
pub fn run(root: &Path, threshold: f64) -> Result<String> {
    let crates = workspace_crates(root)?;
    let out_dir = root.join("target/llvm-cov");
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let summary_path = out_dir.join("summary.json");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(root)
        .args([
            "llvm-cov",
            "--workspace",
            "--exclude",
            "xtask",
            "--json",
            "--summary-only",
            "--output-path",
        ])
        .arg(&summary_path)
        .status()
        .map_err(|e| format!("cannot run cargo llvm-cov: {e} (run inside `nix develop`)"))?;
    if !status.success() {
        return Err("cargo llvm-cov failed (see above)".into());
    }
    let summary: Value = serde_json::from_str(&read(&summary_path)?).map_err(|e| e.to_string())?;
    let (table, failures) = evaluate(&per_crate(&summary, &crates), &crates, threshold);
    if failures.is_empty() {
        Ok(table)
    } else {
        Err(format!("{table}\n{}", failures.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn files_go_to_the_innermost_crate_and_threshold_applies() {
        let crates = vec![
            Crate {
                name: "glfos-panel-api".into(),
                dir: "/r/crates/panel-api".into(),
                gated: true,
            },
            Crate {
                name: "glfos-panel-view".into(),
                dir: "/r/crates/panel-api/view".into(),
                gated: false,
            },
        ];
        let summary = json!({"data": [{"files": [
            {"filename": "/r/crates/panel-api/src/lib.rs", "summary": {"lines": {"count": 100, "covered": 70}}},
            {"filename": "/r/crates/panel-api/view/src/lib.rs", "summary": {"lines": {"count": 10, "covered": 0}}},
            {"filename": "/elsewhere/x.rs", "summary": {"lines": {"count": 5, "covered": 5}}}
        ]}]});
        let per = per_crate(&summary, &crates);
        assert_eq!(per["glfos-panel-api"], (100, 70));
        assert_eq!(per["glfos-panel-view"], (10, 0));
        let (_, failures) = evaluate(&per, &crates, 80.0);
        assert_eq!(failures.len(), 1);
        assert!(failures[0].starts_with("glfos-panel-api: 70.0 %"));
        let (_, failures) = evaluate(&per, &crates, 70.0);
        assert!(failures.is_empty());
    }
}
