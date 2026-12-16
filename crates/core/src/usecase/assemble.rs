//! Assemblage du plan d'application (spec §5.1, étapes 1 et 2 ; §4.4, §5.4).
//!
//! 1. [`collect`] : contribution et migrations de chaque panneau qui a des
//!    modifications en attente (validation du panneau d'abord, §3.3) ;
//! 2. [`assemble`] : fusion en un [`ApplyPlan`] :
//!    - panneaux triés par identifiant : le plan ne dépend pas de l'ordre
//!      des panneaux ;
//!    - mode de reconstruction le plus fort (`none < switch < boot`), au
//!      moins `switch` dès qu'un fichier change ;
//!    - opérations du socle (`GLF-Apps/default.nix`, import `./GLF-Apps`) ;
//!    - secrets triés par identifiant, transmis à part du plan ;
//!    - liste blanche et cohérence vérifiées avant l'envoi (le helper les
//!      revérifie, §5.2).

use std::collections::{BTreeMap, BTreeSet};

use glfos_panel_api::{
    Contribution, ExpectedFile, FileOp, NixosPath, PanelBackend, PanelDescriptor, PanelError,
    RebuildMode, Secret,
};

use super::editor::NixEditor;
use super::whitelist::{NotAllowed, Whitelist};
use super::wiring::{wiring_ops, WiringError, WiringState};
use crate::entity::{ApplyPlan, ApplyRequest, HelperCommand, PanelPlan, PlanError, PlanLimits};

/// Ce qu'un panneau soumet au plan.
#[derive(Debug, Clone)]
pub struct PanelSubmission {
    /// Panneau émetteur.
    pub descriptor: &'static PanelDescriptor,
    /// Sa contribution (§4.4).
    pub contribution: Contribution,
    /// Opérations de ses migrations, éléments exclus par l'utilisateur
    /// retirés (§4.6, point 5).
    pub migrations: Vec<FileOp>,
}

/// Échec d'un panneau à la collecte : l'application est bloquée et
/// l'interface renvoie au panneau fautif (§3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelFailure {
    /// Panneau fautif.
    pub panel: &'static str,
    /// Erreur : [`PanelError::Invalid`] pour une validation échouée,
    /// [`PanelError::Degraded`] pour un panneau en lecture seule…
    pub error: PanelError,
}

/// Éléments de migration exclus par l'utilisateur, par identifiant de
/// migration ([`Migration::id`](glfos_panel_api::Migration::id)).
pub type MigrationChoices = BTreeMap<String, Vec<String>>;

/// Contribution et migrations d'un panneau ; `Ok(None)` s'il n'a rien à
/// appliquer. Un panneau sans modification en attente n'est pas interrogé
/// (un panneau en `Degraded` refuserait de contribuer).
pub fn collect_panel(
    backend: &dyn PanelBackend,
    excluded: &MigrationChoices,
) -> Result<Option<PanelSubmission>, PanelError> {
    let migrations = backend.migrations();
    if !backend.has_pending_changes() && migrations.is_empty() {
        return Ok(None);
    }
    backend.validate().map_err(PanelError::Invalid)?;
    let contribution = backend.contribution()?;
    let mut migration_ops = Vec::new();
    for migration in &migrations {
        let skip = excluded
            .get(migration.id())
            .map(Vec::as_slice)
            .unwrap_or_default();
        migration_ops.extend(migration.operations(skip)?);
    }
    if contribution.is_empty() && contribution.secrets.is_empty() && migration_ops.is_empty() {
        return Ok(None);
    }
    Ok(Some(PanelSubmission {
        descriptor: backend.descriptor(),
        contribution,
        migrations: migration_ops,
    }))
}

/// Collecte tous les panneaux. Toutes les erreurs sont renvoyées ensemble,
/// pour que l'interface puisse marquer chaque panneau fautif.
pub fn collect<'a>(
    backends: impl IntoIterator<Item = &'a dyn PanelBackend>,
    excluded: &MigrationChoices,
) -> Result<Vec<PanelSubmission>, Vec<PanelFailure>> {
    let mut submissions = Vec::new();
    let mut failures = Vec::new();
    for backend in backends {
        match collect_panel(backend, excluded) {
            Ok(Some(s)) => submissions.push(s),
            Ok(None) => {}
            Err(error) => failures.push(PanelFailure {
                panel: backend.descriptor().id,
                error,
            }),
        }
    }
    if failures.is_empty() {
        Ok(submissions)
    } else {
        Err(failures)
    }
}

/// Plan prêt à être envoyé au helper, avec ses secrets (jamais sérialisés
/// dans le plan, §5.2).
#[derive(Debug, Clone)]
pub struct AssembledPlan {
    /// Plan.
    pub plan: ApplyPlan,
    /// Secrets, dans l'ordre de `plan.secrets`.
    pub secrets: Vec<Secret>,
}

impl AssembledPlan {
    /// Requête d'application différée (`apply`).
    pub fn request(&self) -> ApplyRequest {
        ApplyRequest::new(HelperCommand::Apply, self.plan.clone())
    }

    /// Vrai si un redémarrage sera nécessaire (mode `boot`, §5.4).
    pub fn reboot_required(&self) -> bool {
        self.plan.rebuild == RebuildMode::Boot
    }
}

/// Le plan ne peut pas être assemblé.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssembleError {
    /// Rien à appliquer.
    #[error("nothing to apply")]
    Empty,
    /// Deux soumissions pour le même panneau.
    #[error("panel {0:?} submitted twice")]
    DuplicatePanel(String),
    /// Opération hors liste blanche (bogue du panneau).
    #[error(transparent)]
    NotAllowed(#[from] NotAllowed),
    /// Opérations incohérentes sur un même fichier.
    #[error(transparent)]
    Inconsistent(#[from] InconsistentPlan),
    /// Deux secrets de même identifiant.
    #[error("secret {0:?} provided twice")]
    DuplicateSecret(String),
    /// Branchement impossible (import `./GLF-Apps` à ajouter à la main…).
    #[error(transparent)]
    Wiring(#[from] WiringError),
    /// Plan hors des limites du protocole (§5.8).
    #[error(transparent)]
    Shape(#[from] PlanError),
}

/// Opérations incohérentes sur un même fichier (§5.8).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{path}: {reason}")]
pub struct InconsistentPlan {
    /// Fichier concerné.
    pub path: String,
    /// Raison, en anglais.
    pub reason: &'static str,
}

/// Vérifie la cohérence des opérations d'un plan, fichier par fichier :
/// toutes portent le même état attendu (celui de la lecture), et une
/// écriture complète ou une suppression est seule sur son fichier.
/// Utilisée par l'interface et par le helper.
pub fn check_consistency(plan: &ApplyPlan) -> Result<(), InconsistentPlan> {
    let mut seen: BTreeMap<&NixosPath, (&ExpectedFile, bool, usize)> = BTreeMap::new();
    for op in plan.all_file_ops() {
        let whole = matches!(op, FileOp::Write { .. } | FileOp::Delete { .. });
        let entry = seen.entry(op.path()).or_insert((op.expected(), false, 0));
        let fail = |reason| InconsistentPlan {
            path: op.path().to_string(),
            reason,
        };
        if entry.0 != op.expected() {
            return Err(fail("operations expect different file states"));
        }
        if entry.1 || (whole && entry.2 > 0) {
            return Err(fail(
                "a whole-file write or delete cannot be combined with another operation",
            ));
        }
        entry.1 |= whole;
        entry.2 += 1;
    }
    Ok(())
}

/// Fusionne les soumissions des panneaux en un plan (§5.1, étape 2).
///
/// `descriptors` : tous les panneaux compilés (`glfos_registry::descriptors()`),
/// pour la liste blanche et `GLF-Apps/default.nix`.
pub fn assemble(
    submissions: Vec<PanelSubmission>,
    descriptors: &[&'static PanelDescriptor],
    wiring: &WiringState,
    editor: &dyn NixEditor,
) -> Result<AssembledPlan, AssembleError> {
    let whitelist = Whitelist::new(descriptors);
    let mut by_panel = BTreeMap::new();
    for submission in submissions {
        let id = submission.descriptor.id;
        if by_panel.insert(id, submission).is_some() {
            return Err(AssembleError::DuplicatePanel(id.to_owned()));
        }
    }

    let mut rebuild = RebuildMode::None;
    let mut panels = Vec::new();
    let mut secrets: BTreeMap<String, Secret> = BTreeMap::new();
    for (id, submission) in by_panel {
        let PanelSubmission {
            descriptor,
            contribution,
            migrations,
        } = submission;
        let mut files = migrations;
        files.extend(contribution.files);
        for op in &files {
            whitelist.check_panel(id, op)?;
        }
        for secret in contribution.secrets {
            let key = secret.id().to_string();
            if secrets.insert(key.clone(), secret).is_some() {
                return Err(AssembleError::DuplicateSecret(key));
            }
        }
        rebuild = rebuild.max(contribution.rebuild);
        if files.is_empty() && contribution.actions.is_empty() {
            continue;
        }
        panels.push(PanelPlan {
            panel: id.to_owned(),
            data_version: descriptor.data_version,
            files,
            actions: contribution.actions,
        });
    }

    let wiring_ops = wiring_ops(
        wiring,
        descriptors,
        panels.iter().flat_map(|p| p.files.iter()),
        editor,
    )?;
    let mut plan = ApplyPlan {
        rebuild,
        wiring: wiring_ops,
        panels,
        secrets: Vec::new(),
    };
    if plan.file_op_count() > 0 {
        plan.rebuild = plan.rebuild.max(RebuildMode::Switch);
    }
    let secrets: Vec<Secret> = secrets.into_values().collect();
    plan.secrets = secrets.iter().map(|s| s.id().clone()).collect();
    if plan.is_empty() {
        return Err(AssembleError::Empty);
    }
    whitelist.check_plan(&plan)?;
    check_consistency(&plan)?;
    plan.check_shape(&PlanLimits::DEFAULT)?;
    Ok(AssembledPlan { plan, secrets })
}

/// Identifiants des panneaux d'un plan (pour le résumé et le rechargement).
pub fn plan_panels(plan: &ApplyPlan) -> BTreeSet<&str> {
    plan.panels.iter().map(|p| p.panel.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usecase::whitelist::{CUSTOMIZED_NIX, CUSTOMIZER_STATE, GLF_APPS_INDEX};
    use crate::usecase::wiring::tests::{TextEditor, INSTALLER};
    use crate::usecase::wiring::ReadFile;
    use glfos_panel_api::secrecy::SecretString;
    use glfos_panel_api::{PanelGroup, SecretId};

    static A: PanelDescriptor = PanelDescriptor {
        id: "alpha",
        title: "A",
        icon_name: "x",
        group: PanelGroup::System,
        order: 1,
        keywords: &[],
        managed_files: &["alpha.nix"],
        legacy_files: &["customConfig/alpha.nix"],
        data_version: 3,
    };
    static B: PanelDescriptor = PanelDescriptor {
        id: "beta",
        title: "B",
        icon_name: "x",
        group: PanelGroup::System,
        order: 1,
        keywords: &[],
        managed_files: &["beta.nix"],
        legacy_files: &[],
        data_version: 1,
    };

    fn p(s: &str) -> NixosPath {
        NixosPath::new(s).unwrap()
    }

    fn wiring() -> WiringState {
        WiringState {
            index: ReadFile::new(p(GLF_APPS_INDEX), None),
            custom_default: ReadFile::new(
                p("customConfig/default.nix"),
                Some(INSTALLER.as_bytes().to_vec()),
            ),
            configuration: ReadFile::new(p("configuration.nix"), None),
            existing_modules: BTreeSet::new(),
        }
    }

    fn write(path: &str) -> FileOp {
        FileOp::Write {
            path: p(path),
            content: "{ }\n".into(),
            expected: ExpectedFile::Absent,
        }
    }

    fn secret(id: &str) -> Secret {
        Secret::new(
            SecretId::new(id).unwrap(),
            SecretString::from("s3cret".to_owned()),
        )
    }

    fn submission(d: &'static PanelDescriptor, rebuild: RebuildMode) -> PanelSubmission {
        PanelSubmission {
            descriptor: d,
            contribution: Contribution {
                files: vec![write(&format!("customConfig/GLF-Apps/{0}/{0}.nix", d.id))],
                actions: vec![serde_json::json!({"type": "x"})],
                rebuild,
                secrets: vec![secret(&format!("{}:pin", d.id))],
            },
            migrations: vec![],
        }
    }

    #[test]
    fn merge_is_order_independent_and_takes_strongest_mode() {
        let descriptors = [&A, &B];
        let one = assemble(
            vec![
                submission(&A, RebuildMode::Switch),
                submission(&B, RebuildMode::Boot),
            ],
            &descriptors,
            &wiring(),
            &TextEditor,
        )
        .unwrap();
        let two = assemble(
            vec![
                submission(&B, RebuildMode::Boot),
                submission(&A, RebuildMode::Switch),
            ],
            &descriptors,
            &wiring(),
            &TextEditor,
        )
        .unwrap();
        assert_eq!(one.plan, two.plan);
        assert_eq!(one.plan.rebuild, RebuildMode::Boot);
        assert!(one.reboot_required());
        assert_eq!(
            one.plan
                .panels
                .iter()
                .map(|p| p.panel.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "beta"]
        );
        assert_eq!(one.plan.panels[0].data_version, 3);
        assert_eq!(
            one.plan
                .secrets
                .iter()
                .map(SecretId::as_str)
                .collect::<Vec<_>>(),
            ["alpha:pin", "beta:pin"]
        );
        assert_eq!(one.secrets.len(), 2);
        // Socle : index régénéré + import ./GLF-Apps.
        assert_eq!(one.plan.wiring.len(), 2);
        assert!(!serde_json::to_string(&one.request())
            .unwrap()
            .contains("s3cret"));
    }

    #[test]
    fn file_changes_need_at_least_switch() {
        let mut s = submission(&A, RebuildMode::None);
        s.contribution.secrets.clear();
        let plan = assemble(vec![s], &[&A], &wiring(), &TextEditor).unwrap();
        assert_eq!(plan.plan.rebuild, RebuildMode::Switch);
    }

    #[test]
    fn migrations_come_first_and_are_whitelisted() {
        let mut s = submission(&A, RebuildMode::Switch);
        s.migrations = vec![FileOp::Delete {
            path: p("customConfig/alpha.nix"),
            expected: ExpectedFile::Absent,
        }];
        let plan = assemble(vec![s.clone()], &[&A], &wiring(), &TextEditor).unwrap();
        assert_eq!(plan.plan.panels[0].files[0].kind(), "delete");

        s.migrations = vec![FileOp::Delete {
            path: p("configuration.nix"),
            expected: ExpectedFile::Absent,
        }];
        assert!(matches!(
            assemble(vec![s], &[&A], &wiring(), &TextEditor),
            Err(AssembleError::NotAllowed(_))
        ));
    }

    #[test]
    fn errors() {
        assert_eq!(
            assemble(vec![], &[&A], &wiring(), &TextEditor).unwrap_err(),
            AssembleError::Empty
        );
        let dup = assemble(
            vec![
                submission(&A, RebuildMode::Switch),
                submission(&A, RebuildMode::Switch),
            ],
            &[&A],
            &wiring(),
            &TextEditor,
        );
        assert!(matches!(dup, Err(AssembleError::DuplicatePanel(_))));
        let mut b = submission(&B, RebuildMode::Switch);
        b.contribution.secrets = vec![secret("alpha:pin")];
        let dup_secret = assemble(
            vec![submission(&A, RebuildMode::Switch), b],
            &[&A, &B],
            &wiring(),
            &TextEditor,
        );
        assert!(matches!(dup_secret, Err(AssembleError::DuplicateSecret(_))));
        let mut broken = wiring();
        broken.custom_default.content = None;
        assert!(matches!(
            assemble(
                vec![submission(&A, RebuildMode::Switch)],
                &[&A],
                &broken,
                &TextEditor
            ),
            Err(AssembleError::Wiring(WiringError::ManualImport(_)))
        ));
    }

    #[test]
    fn consistency() {
        let region = |expected: ExpectedFile| FileOp::EditRegion {
            path: p(CUSTOMIZED_NIX),
            region: "r".into(),
            content: String::new(),
            expected,
        };
        let plan = |a: FileOp, b: FileOp| ApplyPlan {
            rebuild: RebuildMode::Switch,
            wiring: vec![],
            panels: vec![
                PanelPlan {
                    panel: "alpha".into(),
                    data_version: 1,
                    files: vec![a],
                    actions: vec![],
                },
                PanelPlan {
                    panel: "beta".into(),
                    data_version: 1,
                    files: vec![b],
                    actions: vec![],
                },
            ],
            secrets: vec![],
        };
        let sha = ExpectedFile::from_content(Some(b"x"));
        assert!(check_consistency(&plan(region(sha.clone()), region(sha.clone()))).is_ok());
        assert!(
            check_consistency(&plan(region(sha.clone()), region(ExpectedFile::Absent))).is_err()
        );
        assert!(check_consistency(&plan(write(CUSTOMIZED_NIX), write(CUSTOMIZED_NIX))).is_err());
        assert!(
            check_consistency(&plan(region(ExpectedFile::Absent), write(CUSTOMIZED_NIX))).is_err()
        );
    }

    #[test]
    fn edit_keys_from_several_panels_combine_but_not_with_a_whole_write() {
        use glfos_panel_api::{KeyValue, StateSection};
        let keys = |expected: ExpectedFile, key: &str| FileOp::EditKeys {
            path: p(CUSTOMIZER_STATE),
            section: StateSection::Advanced,
            set: [(key.to_owned(), KeyValue::Text("v".into()))].into(),
            remove: vec![],
            expected,
        };
        let plan = |ops: Vec<FileOp>| ApplyPlan {
            rebuild: RebuildMode::Switch,
            wiring: vec![],
            panels: ops
                .into_iter()
                .enumerate()
                .map(|(i, op)| PanelPlan {
                    panel: format!("p{i}"),
                    data_version: 1,
                    files: vec![op],
                    actions: vec![],
                })
                .collect(),
            secrets: vec![],
        };
        let sha = ExpectedFile::from_content(Some(b"x"));
        let three = plan(vec![
            keys(sha.clone(), "a"),
            keys(sha.clone(), "b"),
            keys(sha.clone(), "c"),
        ]);
        assert!(check_consistency(&three).is_ok());
        assert!(check_consistency(&plan(vec![
            keys(sha.clone(), "a"),
            keys(ExpectedFile::Absent, "b")
        ]))
        .is_err());
        // Écriture complète + EditKeys, dans les deux ordres : refusé.
        for ops in [
            vec![write(CUSTOMIZER_STATE), keys(sha.clone(), "a")],
            vec![keys(sha, "a"), write(CUSTOMIZER_STATE)],
        ] {
            assert!(check_consistency(&plan(ops)).is_err());
        }
    }

    #[test]
    fn two_panels_edit_the_state_file_in_one_plan() {
        use glfos_panel_api::{KeyValue, StateSection};
        let sha = ExpectedFile::from_content(Some(b"x"));
        let keys = |d: &'static PanelDescriptor, key: &str| {
            let mut s = submission(d, RebuildMode::Switch);
            s.contribution.secrets.clear();
            s.contribution.files = vec![FileOp::EditKeys {
                path: p(CUSTOMIZER_STATE),
                section: StateSection::Advanced,
                set: [(key.to_owned(), KeyValue::Text("v".into()))].into(),
                remove: vec![],
                expected: sha.clone(),
            }];
            s
        };
        let plan = assemble(
            vec![keys(&A, "hostname"), keys(&B, "accounts")],
            &[&A, &B],
            &wiring(),
            &TextEditor,
        )
        .unwrap();
        let on_state = plan
            .plan
            .all_file_ops()
            .filter(|op| op.path().as_str() == CUSTOMIZER_STATE)
            .count();
        assert_eq!(on_state, 2);
        // Le même panneau qui écrit tout le fichier : toujours refusé.
        let mut whole = keys(&B, "x");
        whole.contribution.files = vec![FileOp::Write {
            path: p(CUSTOMIZER_STATE),
            content: "{ }\n".into(),
            expected: sha.clone(),
        }];
        assert!(matches!(
            assemble(
                vec![keys(&A, "hostname"), whole],
                &[&A, &B],
                &wiring(),
                &TextEditor
            ),
            Err(AssembleError::Inconsistent(_))
        ));
    }
}
