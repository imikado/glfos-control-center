//! Validation globale du plan avant l'envoi au helper (spec §5.1, étape 3).
//!
//! Le helper refait tout en root (§5.2) : cette étape sert à signaler une
//! erreur **avant** de demander le mot de passe, et à renvoyer au panneau
//! fautif.

use glfos_panel_api::FileOp;

use super::assemble::check_consistency;
use super::whitelist::Whitelist;
use crate::contract::NixEvaluator;
use crate::entity::{ApplyPlan, PlanLimits};

/// Problème trouvé dans le plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanProblem {
    /// Panneau concerné (`None` : socle ou plan entier).
    pub panel: Option<String>,
    /// Fichier concerné.
    pub path: Option<String>,
    /// Message en anglais (erreur de Nix, de JSON, de liste blanche…).
    pub message: String,
}

impl PlanProblem {
    fn new(panel: Option<&str>, path: Option<&str>, message: impl Into<String>) -> Self {
        PlanProblem {
            panel: panel.map(str::to_owned),
            path: path.map(str::to_owned),
            message: message.into(),
        }
    }
}

/// Vérifie le contenu d'un fichier écrit en entier : `nix-instantiate
/// --parse` pour un `.nix`, JSON valide pour un `.json` (§4.5, §5.8).
pub fn check_content(path: &str, content: &str, nix: &dyn NixEvaluator) -> Result<(), String> {
    if path.ends_with(".nix") {
        nix.parse_check(content).map_err(|e| e.to_string())
    } else if path.ends_with(".json") {
        serde_json::from_str::<serde_json::Value>(content)
            .map(|_| ())
            .map_err(|e| format!("invalid JSON: {e}"))
    } else {
        Ok(())
    }
}

/// Validation globale : forme, liste blanche, cohérence par fichier, syntaxe
/// des fichiers écrits en entier. Tous les problèmes sont renvoyés ensemble.
pub fn validate_plan(
    plan: &ApplyPlan,
    whitelist: &Whitelist,
    nix: &dyn NixEvaluator,
) -> Result<(), Vec<PlanProblem>> {
    let mut problems = Vec::new();
    if let Err(e) = plan.check_shape(&PlanLimits::DEFAULT) {
        problems.push(PlanProblem::new(None, None, e.to_string()));
    }
    if let Err(e) = check_consistency(plan) {
        problems.push(PlanProblem::new(None, Some(&e.path), e.reason));
    }
    let ops = plan.wiring.iter().map(|op| (None, op)).chain(
        plan.panels
            .iter()
            .flat_map(|p| p.files.iter().map(move |op| (Some(p.panel.as_str()), op))),
    );
    for (panel, op) in ops {
        let allowed = match panel {
            None => whitelist.check_wiring(op),
            Some(id) => whitelist.check_panel(id, op),
        };
        if let Err(e) = allowed {
            problems.push(PlanProblem::new(
                panel,
                Some(op.path().as_str()),
                e.to_string(),
            ));
            continue;
        }
        if let FileOp::Write { path, content, .. } = op {
            if let Err(e) = check_content(path.as_str(), content, nix) {
                problems.push(PlanProblem::new(panel, Some(path.as_str()), e));
            }
        }
    }
    for panel in &plan.panels {
        match whitelist.descriptor(&panel.panel) {
            Some(d) if d.data_version != panel.data_version => problems.push(PlanProblem::new(
                Some(&panel.panel),
                None,
                format!(
                    "data_version {} differs from the panel's {}",
                    panel.data_version, d.data_version
                ),
            )),
            Some(_) => {}
            None => problems.push(PlanProblem::new(Some(&panel.panel), None, "unknown panel")),
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::contract::PortError;
    use crate::entity::PanelPlan;
    use glfos_panel_api::{ExpectedFile, NixosPath, PanelDescriptor, PanelGroup, RebuildMode};

    /// `parse_check` refuse tout texte qui contient `syntax error`.
    struct FakeNix;
    impl NixEvaluator for FakeNix {
        fn parse_check(&self, source: &str) -> Result<(), PortError> {
            if source.contains("syntax error") {
                Err(PortError::Parse {
                    what: "nix".into(),
                    message: "unexpected token".into(),
                })
            } else {
                Ok(())
            }
        }
        fn eval_json(&self, _: &str) -> Result<serde_json::Value, PortError> {
            Err(PortError::NotImplemented("eval_json"))
        }
        fn toplevel_drv_path(&self, _: &Path, _: &str) -> Result<String, PortError> {
            Err(PortError::NotImplemented("toplevel"))
        }
    }

    static A: PanelDescriptor = PanelDescriptor {
        id: "alpha",
        title: "A",
        icon_name: "x",
        group: PanelGroup::System,
        order: 1,
        keywords: &[],
        managed_files: &["alpha.nix", "settings.json"],
        legacy_files: &[],
        data_version: 1,
    };

    fn write(path: &str, content: &str) -> FileOp {
        FileOp::Write {
            path: NixosPath::new(path).unwrap(),
            content: content.into(),
            expected: ExpectedFile::Absent,
        }
    }

    fn plan(files: Vec<FileOp>, data_version: u32) -> ApplyPlan {
        ApplyPlan {
            rebuild: RebuildMode::Switch,
            wiring: vec![],
            panels: vec![PanelPlan {
                panel: "alpha".into(),
                data_version,
                files,
                actions: vec![],
            }],
            secrets: vec![],
        }
    }

    #[test]
    fn valid_plan() {
        let wl = Whitelist::new(&[&A]);
        let p = plan(
            vec![
                write("customConfig/GLF-Apps/alpha/alpha.nix", "{ }"),
                write("customConfig/GLF-Apps/alpha/settings.json", "{}"),
            ],
            1,
        );
        assert_eq!(validate_plan(&p, &wl, &FakeNix), Ok(()));
    }

    #[test]
    fn all_problems_are_reported() {
        let wl = Whitelist::new(&[&A]);
        let p = plan(
            vec![
                write("customConfig/GLF-Apps/alpha/alpha.nix", "syntax error"),
                write("customConfig/GLF-Apps/alpha/settings.json", "{"),
                write("configuration.nix", "{ }"),
            ],
            2,
        );
        let problems = validate_plan(&p, &wl, &FakeNix).unwrap_err();
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems.iter().all(|p| p.panel.as_deref() == Some("alpha")));
    }
}
