//! Assemblage provisoire du plan d'application (spec §5.1 étape 2).
//!
//! **Provisoire** : la fusion des contributions, `GLF-Apps/default.nix` et
//! l'import `./GLF-Apps` (le `wiring` du plan) appartiennent aux cas
//! d'usage de `glfos-core` (IMPL-03, `REQ-IMPL-04-001`). Ce module fait la
//! fusion minimale (panneaux triés, mode le plus fort, migrations, secrets)
//! pour que l'interface fonctionne d'ici là ; il sera remplacé par l'appel
//! au cas d'usage, sans changer le reste de la fenêtre.

use glfos_core::entity::{ApplyPlan, ApplyRequest, HelperCommand, PanelPlan, PlanLimits};
use glfos_panel_api::{Contribution, FileOp, PanelDescriptor, Secret};

/// Contribution d'un panneau, avec les opérations de ses migrations.
pub struct PanelContribution {
    /// Panneau émetteur.
    pub descriptor: &'static PanelDescriptor,
    /// Contribution (`PanelBackend::contribution`).
    pub contribution: Contribution,
    /// Opérations des migrations détectées (`Migration::operations`).
    pub migrations: Vec<FileOp>,
}

/// Plan prêt à envoyer, et ses secrets (jamais sérialisés dans le plan).
pub struct AssembledPlan {
    /// Requête `apply`.
    pub request: ApplyRequest,
    /// Secrets, dans l'ordre de `plan.secrets`.
    pub secrets: Vec<Secret>,
}

impl std::fmt::Debug for AssembledPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssembledPlan")
            .field("request", &self.request)
            .field("secrets", &self.secrets.len())
            .finish()
    }
}

/// Fusionne les contributions : panneaux triés par identifiant (plan
/// indépendant de l'ordre des panneaux), mode de reconstruction le plus fort
/// (§5.4), migrations avant les écritures du panneau, secrets déclarés.
/// Vérifie la forme du plan (limites de §5.8) avant l'envoi.
pub fn assemble(mut contributions: Vec<PanelContribution>) -> Result<AssembledPlan, String> {
    contributions.sort_by_key(|c| c.descriptor.id);
    let mut plan = ApplyPlan::default();
    let mut secrets = Vec::new();
    for item in contributions {
        let PanelContribution {
            descriptor,
            contribution,
            migrations,
        } = item;
        plan.rebuild = plan.rebuild.max(contribution.rebuild);
        let mut files = migrations;
        files.extend(contribution.files);
        if files.is_empty() && contribution.actions.is_empty() {
            continue;
        }
        for secret in contribution.secrets {
            plan.secrets.push(secret.id().clone());
            secrets.push(secret);
        }
        plan.panels.push(PanelPlan {
            panel: descriptor.id.to_owned(),
            data_version: descriptor.data_version,
            files,
            actions: contribution.actions,
        });
    }
    plan.check_shape(&PlanLimits::DEFAULT)
        .map_err(|e| e.to_string())?;
    Ok(AssembledPlan {
        request: ApplyRequest::new(HelperCommand::Apply, plan),
        secrets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_panel_api::secrecy::SecretString;
    use glfos_panel_api::{ExpectedFile, NixosPath, PanelGroup, RebuildMode, SecretId};

    static A: PanelDescriptor = PanelDescriptor {
        id: "alpha",
        title: "Alpha",
        icon_name: "x",
        group: PanelGroup::System,
        order: 1,
        keywords: &[],
        managed_files: &["a.nix"],
        legacy_files: &[],
        data_version: 2,
    };
    static B: PanelDescriptor = PanelDescriptor { id: "beta", ..A };

    fn write(path: &str) -> FileOp {
        FileOp::Write {
            path: NixosPath::new(path).unwrap(),
            content: "{ }\n".into(),
            expected: ExpectedFile::Absent,
        }
    }

    fn contribution(rebuild: RebuildMode, file: &str) -> Contribution {
        Contribution {
            files: vec![write(file)],
            rebuild,
            ..Contribution::default()
        }
    }

    #[test]
    fn panels_sorted_and_strongest_mode() {
        let plan = assemble(vec![
            PanelContribution {
                descriptor: &B,
                contribution: contribution(RebuildMode::Boot, "customConfig/GLF-Apps/beta/a.nix"),
                migrations: vec![],
            },
            PanelContribution {
                descriptor: &A,
                contribution: contribution(
                    RebuildMode::Switch,
                    "customConfig/GLF-Apps/alpha/a.nix",
                ),
                migrations: vec![FileOp::Delete {
                    path: NixosPath::new("customConfig/alpha.nix").unwrap(),
                    expected: ExpectedFile::Absent,
                }],
            },
        ])
        .unwrap();
        let p = &plan.request.plan;
        assert_eq!(p.rebuild, RebuildMode::Boot);
        let ids: Vec<_> = p.panels.iter().map(|p| p.panel.as_str()).collect();
        assert_eq!(ids, ["alpha", "beta"]);
        assert_eq!(p.panels[0].data_version, 2);
        assert_eq!(p.panels[0].files[0].kind(), "delete");
        assert_eq!(p.file_op_count(), 3);
    }

    #[test]
    fn secrets_are_declared_but_not_serialized() {
        let id = SecretId::new("alpha:pin").unwrap();
        let c = Contribution {
            actions: vec![serde_json::json!({"type": "x", "secret": "alpha:pin"})],
            secrets: vec![Secret::new(
                id.clone(),
                SecretString::from("hunter2".to_owned()),
            )],
            ..Contribution::default()
        };
        let plan = assemble(vec![PanelContribution {
            descriptor: &A,
            contribution: c,
            migrations: vec![],
        }])
        .unwrap();
        assert_eq!(plan.request.plan.secrets, vec![id]);
        assert_eq!(plan.secrets.len(), 1);
        let json = serde_json::to_string(&plan.request).unwrap();
        assert!(!json.contains("hunter2"));
        assert!(!format!("{plan:?}").contains("hunter2"));
    }

    #[test]
    fn empty_plan_is_refused() {
        assert!(assemble(vec![]).is_err());
        assert!(assemble(vec![PanelContribution {
            descriptor: &A,
            contribution: Contribution::empty(),
            migrations: vec![],
        }])
        .is_err());
    }
}
