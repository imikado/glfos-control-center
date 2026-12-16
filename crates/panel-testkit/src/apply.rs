//! Application simulée d'opérations sur fichiers ([`FileOp`]) à une
//! [`NixosTree`], comme le ferait le helper (spec §5.1, §5.8) :
//!
//! 1. l'état attendu (`expected`) de **chaque** opération est comparé à
//!    l'arborescence **avant** toute écriture : un seul écart et rien n'est
//!    appliqué ([`ApplyError::Conflict`]) ;
//! 2. les opérations sont appliquées dans l'ordre, avec les fonctions de
//!    `glfos-nix` (imports, régions, blocs `fileSystems`).
//!
//! Ce n'est pas le helper : ni liste blanche, ni sauvegarde, ni droits. La
//! liste blanche est vérifiée par la suite de contrat
//! ([`contract`](crate::contract)) à partir du descripteur.

use glfos_nix::regions::{self, RegionKind};
use glfos_panel_api::{FileOp, NixosPath};

use crate::tree::NixosTree;

/// Échec d'une application simulée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    /// Le fichier n'est pas dans l'état attendu par l'opération (empreinte
    /// périmée, §5.8) : rien n'a été appliqué.
    Conflict {
        /// Fichier.
        path: String,
        /// Opération (`write`, `delete`…).
        op: &'static str,
        /// Détail (`absent` attendu mais présent…).
        detail: String,
    },
    /// L'opération ne peut pas être appliquée au contenu (région absente,
    /// import calculé, bloc introuvable…).
    Edit {
        /// Fichier.
        path: String,
        /// Opération.
        op: &'static str,
        /// Message.
        message: String,
    },
}

impl std::fmt::Display for ApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApplyError::Conflict { path, op, detail } => {
                write!(f, "{op} {path}: stale expected state ({detail})")
            }
            ApplyError::Edit { path, op, message } => write!(f, "{op} {path}: {message}"),
        }
    }
}

impl std::error::Error for ApplyError {}

/// Vérifie l'état attendu de chaque opération, puis les applique toutes.
/// En cas d'erreur, `tree` n'est pas modifiée.
pub fn apply_ops(tree: &mut NixosTree, ops: &[FileOp]) -> Result<(), ApplyError> {
    for op in ops {
        let current = tree.get(op.path().as_str());
        if !op.expected().matches(current) {
            return Err(ApplyError::Conflict {
                path: op.path().to_string(),
                op: op.kind(),
                detail: format!(
                    "expected {}, found {}",
                    describe_expected(op),
                    match current {
                        None => "absent".to_owned(),
                        Some(bytes) =>
                            format!("sha256 {}", glfos_panel_api::Fingerprint::of(bytes)),
                    }
                ),
            });
        }
    }
    let mut next = tree.clone();
    for op in ops {
        next = apply_one(next, op)?;
    }
    *tree = next;
    Ok(())
}

fn describe_expected(op: &FileOp) -> String {
    match op.expected() {
        glfos_panel_api::ExpectedFile::Absent => "absent".into(),
        glfos_panel_api::ExpectedFile::Sha256(f) => format!("sha256 {f}"),
    }
}

fn edit_error(path: &NixosPath, op: &'static str, message: impl ToString) -> ApplyError {
    ApplyError::Edit {
        path: path.to_string(),
        op,
        message: message.to_string(),
    }
}

/// Texte actuel d'un fichier à modifier (il doit exister).
fn text_of(tree: &NixosTree, path: &NixosPath, op: &'static str) -> Result<String, ApplyError> {
    let bytes = tree
        .get(path.as_str())
        .ok_or_else(|| edit_error(path, op, "file does not exist"))?;
    String::from_utf8(bytes.to_vec()).map_err(|_| edit_error(path, op, "not UTF-8"))
}

/// Nom de région du plan → région de `customized.nix`.
pub fn region_kind(name: &str) -> Option<RegionKind> {
    match name {
        "glf-customizer managed" | "managed" => Some(RegionKind::Managed),
        "glf-customizer persistent" | "persistent" => Some(RegionKind::Persistent),
        _ => None,
    }
}

/// `fileSystems."/data"` → `/data`.
pub fn mount_point_of_block(block: &str) -> Option<&str> {
    block
        .strip_prefix("fileSystems.\"")?
        .strip_suffix('"')
        .filter(|mp| mp.starts_with('/'))
}

fn apply_one(tree: NixosTree, op: &FileOp) -> Result<NixosTree, ApplyError> {
    let kind = op.kind();
    Ok(match op {
        FileOp::Write { path, content, .. } => tree.with_file(path.as_str(), content),
        FileOp::Delete { path, .. } => tree.without(path.as_str()),
        FileOp::EditRegion {
            path,
            region,
            content,
            ..
        } => {
            let source = text_of(&tree, path, kind)?;
            let region_kind = region_kind(region)
                .ok_or_else(|| edit_error(path, kind, format!("unknown region {region:?}")))?;
            let out =
                regions::replace(&source, region_kind, &regions::render(region_kind, content))
                    .ok_or_else(|| {
                        edit_error(path, kind, format!("region {region:?} not found"))
                    })?;
            tree.with_file(path.as_str(), out)
        }
        FileOp::AddImport { path, import, .. } => {
            let source = text_of(&tree, path, kind)?;
            if import != glfos_nix::imports::GLF_APPS_IMPORT {
                return Err(edit_error(
                    path,
                    kind,
                    format!("only {} can be added", glfos_nix::imports::GLF_APPS_IMPORT),
                ));
            }
            let out = glfos_nix::imports::ensure_glf_apps(&source)
                .map_err(|e| edit_error(path, kind, e))?;
            tree.with_file(path.as_str(), out)
        }
        FileOp::RemoveImport { path, import, .. } => {
            let source = text_of(&tree, path, kind)?;
            let (out, _) = glfos_nix::imports::remove_imports(&source, &[import.as_str()])
                .map_err(|e| edit_error(path, kind, e))?;
            tree.with_file(path.as_str(), out)
        }
        FileOp::RemoveBlock { path, block, .. } => {
            let source = text_of(&tree, path, kind)?;
            let mp = mount_point_of_block(block)
                .ok_or_else(|| edit_error(path, kind, format!("unsupported block {block:?}")))?;
            let out = glfos_nix::blocks::remove_file_systems(&source, &[mp])
                .map_err(|e| edit_error(path, kind, e))?;
            tree.with_file(path.as_str(), out)
        }
        FileOp::EditKeys {
            path,
            section,
            set,
            remove,
            ..
        } => {
            // Fichier absent : état vide, comme le helper.
            let source = if tree.get(path.as_str()).is_some() {
                text_of(&tree, path, kind)?
            } else {
                String::new()
            };
            let out = glfos_nix::statekeys::edit_keys(&source, *section, set, remove)
                .map_err(|e| edit_error(path, kind, e))?;
            tree.with_file(path.as_str(), out)
        }
    })
}

#[cfg(test)]
mod tests {
    use glfos_panel_api::ExpectedFile;

    use super::*;
    use crate::tree::DEFAULT_NIX;

    fn p(s: &str) -> NixosPath {
        NixosPath::new(s).unwrap()
    }

    fn expected(tree: &NixosTree, rel: &str) -> ExpectedFile {
        ExpectedFile::from_content(tree.get(rel))
    }

    #[test]
    fn write_and_delete_check_expected_state() {
        let mut tree = NixosTree::empty().with_file("a.nix", "old");
        let write = FileOp::Write {
            path: p("a.nix"),
            content: "new".into(),
            expected: expected(&tree, "a.nix"),
        };
        let create = FileOp::Write {
            path: p("b.nix"),
            content: "b".into(),
            expected: ExpectedFile::Absent,
        };
        apply_ops(&mut tree, &[write.clone(), create.clone()]).unwrap();
        assert_eq!(tree.get_str("a.nix").as_deref(), Some("new"));
        // Rejouer le même plan : empreintes périmées, rien ne change.
        let before = tree.clone();
        let err = apply_ops(&mut tree, &[write, create]).unwrap_err();
        assert!(matches!(err, ApplyError::Conflict { op: "write", .. }));
        assert!(err.to_string().contains("stale"));
        assert_eq!(tree, before);
        let delete = FileOp::Delete {
            path: p("b.nix"),
            expected: expected(&tree, "b.nix"),
        };
        apply_ops(&mut tree, &[delete]).unwrap();
        assert!(tree.get("b.nix").is_none());
    }

    #[test]
    fn imports_regions_and_blocks() {
        let mut tree = NixosTree::fresh_install()
            .with_file(
                DEFAULT_NIX,
                "{ ... }:\n{\n  imports = [\n    ./dev.nix\n    ./firewall.nix\n  ];\n}\n",
            )
            .with_file(
                "hardware-configuration.nix",
                "{\n  fileSystems.\"/data\".device = \"/dev/sdb1\";\n  b = 1;\n}\n",
            );
        let default_expected = expected(&tree, DEFAULT_NIX);
        let ops = vec![
            FileOp::RemoveImport {
                path: p(DEFAULT_NIX),
                import: "./firewall.nix".into(),
                expected: default_expected.clone(),
            },
            FileOp::AddImport {
                path: p(DEFAULT_NIX),
                import: "./GLF-Apps".into(),
                expected: default_expected,
            },
            FileOp::EditRegion {
                path: p("customized.nix"),
                region: "glf-customizer managed".into(),
                content: "  glf.profile = \"gaming\";\n".into(),
                expected: expected(&tree, "customized.nix"),
            },
            FileOp::RemoveBlock {
                path: p("hardware-configuration.nix"),
                block: "fileSystems.\"/data\"".into(),
                expected: expected(&tree, "hardware-configuration.nix"),
            },
        ];
        apply_ops(&mut tree, &ops).unwrap();
        let default = tree.get_str(DEFAULT_NIX).unwrap();
        assert!(default.contains("./GLF-Apps"));
        assert!(!default.contains("firewall"));
        assert!(tree
            .get_str("customized.nix")
            .unwrap()
            .contains("glf.profile = \"gaming\";"));
        assert_eq!(
            tree.get_str("hardware-configuration.nix").unwrap(),
            "{\n  b = 1;\n}\n"
        );
    }

    #[test]
    fn edit_errors_leave_the_tree_untouched() {
        let mut tree = NixosTree::fresh_install();
        let before = tree.clone();
        let ops = [
            FileOp::Write {
                path: p("x.nix"),
                content: "x".into(),
                expected: ExpectedFile::Absent,
            },
            FileOp::EditRegion {
                path: p("customized.nix"),
                region: "nope".into(),
                content: String::new(),
                expected: expected(&tree, "customized.nix"),
            },
        ];
        assert!(matches!(
            apply_ops(&mut tree, &ops),
            Err(ApplyError::Edit { .. })
        ));
        assert_eq!(tree, before);
        let missing = FileOp::RemoveImport {
            path: p("nope.nix"),
            import: "./a.nix".into(),
            expected: ExpectedFile::Absent,
        };
        assert!(apply_ops(&mut tree, &[missing]).is_err());
        let other_import = FileOp::AddImport {
            path: p(DEFAULT_NIX),
            import: "./evil.nix".into(),
            expected: expected(&tree, DEFAULT_NIX),
        };
        assert!(apply_ops(&mut tree, &[other_import]).is_err());
    }

    #[test]
    fn helpers() {
        assert_eq!(mount_point_of_block("fileSystems.\"/data\""), Some("/data"));
        assert_eq!(mount_point_of_block("fileSystems.data"), None);
        assert_eq!(region_kind("persistent"), Some(RegionKind::Persistent));
        assert_eq!(region_kind("x"), None);
    }

    #[test]
    fn edit_keys_applies_in_order_and_starts_from_an_absent_file() {
        use glfos_panel_api::{KeyValue, StateSection};
        let state = "glf-customizer-state.nix";
        let mut tree = NixosTree::empty();
        let keys = |expected: ExpectedFile, key: &str| FileOp::EditKeys {
            path: p(state),
            section: StateSection::Advanced,
            set: [(key.to_owned(), KeyValue::Text("v".into()))].into(),
            remove: vec![],
            expected,
        };
        apply_ops(
            &mut tree,
            &[
                keys(ExpectedFile::Absent, "hostname"),
                keys(ExpectedFile::Absent, "accounts"),
            ],
        )
        .unwrap();
        let out = String::from_utf8(tree.get(state).unwrap().to_vec()).unwrap();
        assert!(out.contains("\"hostname\" = \"v\"") && out.contains("\"accounts\" = \"v\""));
        // État attendu périmé : rien n'est appliqué.
        let before = tree.clone();
        assert!(matches!(
            apply_ops(&mut tree, &[keys(ExpectedFile::Absent, "x")]),
            Err(ApplyError::Conflict { .. })
        ));
        assert_eq!(tree, before);
        // Format inconnu : refusé, fichier conservé.
        let mut future =
            NixosTree::empty().with_file(state, "{\n  format = \"glf-customizer-state-v9\";\n}\n");
        let expected = expected(&future, state);
        assert!(matches!(
            apply_ops(&mut future, &[keys(expected, "x")]),
            Err(ApplyError::Edit { .. })
        ));
    }
}
