//! Descripteurs des panneaux inscrits, lus dans le registre compilé.
//!
//! `xtask` ne dépend pas du registre (il doit marcher quand un panneau ne
//! compile pas) : il lance `xtask-registry descriptors`, le même outil
//! compilé avec la feature `registry`, et lit sa sortie JSON.

use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};

use crate::util::Result;

/// Ce que l'outillage utilise d'un `PanelDescriptor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Descriptor {
    /// Identifiant.
    pub id: String,
    /// Titre (msgid).
    pub title: String,
    /// Nom d'icône.
    pub icon_name: String,
    /// Groupe (`system`, `network`, `hardware`).
    pub group: String,
    /// Mots-clés (msgids).
    pub keywords: Vec<String>,
}

impl Descriptor {
    /// Forme JSON échangée entre `xtask-registry` et `xtask`.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "icon_name": self.icon_name,
            "group": self.group,
            "keywords": self.keywords,
        })
    }

    fn from_json(v: &Value) -> Result<Self> {
        let s = |k: &str| {
            v[k].as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("descriptor without {k}: {v}"))
        };
        Ok(Descriptor {
            id: s("id")?,
            title: s("title")?,
            icon_name: s("icon_name")?,
            group: s("group")?,
            keywords: v["keywords"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|k| k.as_str().map(str::to_owned))
                .collect(),
        })
    }
}

/// Lit une liste JSON de descripteurs.
pub fn parse(text: &str) -> Result<Vec<Descriptor>> {
    let v: Value =
        serde_json::from_str(text).map_err(|e| format!("invalid descriptor list: {e}"))?;
    v.as_array()
        .ok_or("descriptor list is not an array")?
        .iter()
        .map(Descriptor::from_json)
        .collect()
}

/// Descripteurs du registre, via `cargo run --bin xtask-registry`.
pub fn from_cargo(root: &Path) -> Result<Vec<Descriptor>> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .current_dir(root)
        .args([
            "run",
            "--quiet",
            "--package",
            "xtask",
            "--features",
            "registry",
            "--bin",
            "xtask-registry",
            "--",
            "descriptors",
        ])
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cannot read the panel registry (does every registered panel compile?):\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let d = Descriptor {
            id: "a".into(),
            title: "A".into(),
            icon_name: "x-symbolic".into(),
            group: "system".into(),
            keywords: vec!["k".into()],
        };
        let text = Value::Array(vec![d.to_json()]).to_string();
        assert_eq!(parse(&text).unwrap(), vec![d]);
        assert!(parse("{}").is_err());
    }
}
