//! Assemblage du plan (spec §5.1 étape 2, §5.4, §8.2 « Propriétés ») :
//! fusion des contributions indépendante de l'ordre des panneaux, mode de
//! reconstruction le plus fort, secrets hors du plan, liste blanche.
//! Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{p, wiring_installer, TextEditor, DESCRIPTORS};
use glfos_core::usecase::{assemble, AssembleError, PanelSubmission};
use glfos_panel_api::secrecy::SecretString;
use glfos_panel_api::{
    Contribution, ExpectedFile, FileOp, PanelDescriptor, RebuildMode, Secret, SecretId,
};
use proptest::prelude::*;

const SECRET: &str = "pr0perty-s3cret";

fn mode(i: u8) -> RebuildMode {
    match i % 3 {
        0 => RebuildMode::None,
        1 => RebuildMode::Switch,
        _ => RebuildMode::Boot,
    }
}

/// Soumission d'un panneau : fichier géré (ou non), action, secret.
fn submission(
    d: &'static PanelDescriptor,
    rebuild: RebuildMode,
    with_file: bool,
    with_action: bool,
    with_secret: bool,
) -> PanelSubmission {
    let mut files = Vec::new();
    if with_file {
        files.push(FileOp::Write {
            path: p(&format!("customConfig/GLF-Apps/{0}/{0}.nix", d.id)),
            content: format!("{{ }} # {}\n", d.id),
            expected: ExpectedFile::Absent,
        });
    }
    let mut secrets = Vec::new();
    if with_secret {
        secrets.push(Secret::new(
            SecretId::new(format!("{}-pw", d.id)).unwrap(),
            SecretString::from(SECRET.to_owned()),
        ));
    }
    PanelSubmission {
        descriptor: d,
        contribution: Contribution {
            files,
            actions: if with_action {
                vec![serde_json::json!({ "type": "noop", "panel": d.id })]
            } else {
                vec![]
            },
            rebuild,
            secrets,
        },
        migrations: vec![],
    }
}

type Spec = (usize, u8, bool, bool, bool);

fn specs() -> impl Strategy<Value = Vec<Spec>> {
    proptest::sample::subsequence(
        (0..DESCRIPTORS.len()).collect::<Vec<_>>(),
        1..=DESCRIPTORS.len(),
    )
    .prop_flat_map(|ids| {
        let n = ids.len();
        (
            Just(ids),
            proptest::collection::vec(
                (any::<u8>(), any::<bool>(), any::<bool>(), any::<bool>()),
                n,
            ),
        )
    })
    .prop_map(|(ids, attrs)| {
        ids.into_iter()
            .zip(attrs)
            .map(|(i, (m, f, a, s))| (i, m, f, a, s))
            .collect()
    })
}

fn build(specs: &[Spec]) -> Vec<PanelSubmission> {
    specs
        .iter()
        .map(|&(i, m, f, a, s)| submission(DESCRIPTORS[i], mode(m), f, a, s))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(300) })]

    #[test]
    fn merged_plan_does_not_depend_on_panel_or_registry_order(
        specs in specs(),
        seed in any::<u64>(),
    ) {
        let reference = assemble(build(&specs), &DESCRIPTORS, &wiring_installer(), &TextEditor);

        // Ordre des soumissions et du registre mélangés.
        let mut shuffled = specs.clone();
        let mut descriptors = DESCRIPTORS.to_vec();
        let mut state = seed;
        for i in (1..shuffled.len()).rev() {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            shuffled.swap(i, (state >> 33) as usize % (i + 1));
        }
        descriptors.rotate_left((seed % DESCRIPTORS.len() as u64) as usize);
        let other = assemble(build(&shuffled), &descriptors, &wiring_installer(), &TextEditor);

        match (&reference, &other) {
            (Ok(a), Ok(b)) => {
                prop_assert_eq!(&a.plan, &b.plan);
                let ids = |s: &[Secret]| s.iter().map(|x| x.id().to_string()).collect::<Vec<_>>();
                prop_assert_eq!(ids(&a.secrets), ids(&b.secrets));
            }
            (Err(a), Err(b)) => prop_assert_eq!(a, b),
            _ => prop_assert!(false, "{reference:?} vs {other:?}"),
        }

        let Ok(plan) = reference else {
            // Seul cas d'échec possible ici : rien à appliquer.
            prop_assert!(matches!(reference, Err(AssembleError::Empty)));
            // Un secret seul (sans fichier ni action) ne justifie pas un plan.
            prop_assert!(specs.iter().all(|&(_, _, f, a, _)| !f && !a));
            return Ok(());
        };
        let plan_ = &plan.plan;

        // Mode le plus fort des contributions, au moins Switch dès qu'un
        // fichier change (§5.4).
        let strongest = specs.iter().map(|&(_, m, ..)| mode(m)).max().unwrap();
        let expected = if plan_.file_op_count() > 0 { strongest.max(RebuildMode::Switch) } else { strongest };
        prop_assert_eq!(plan_.rebuild, expected);
        prop_assert_eq!(plan.reboot_required(), expected == RebuildMode::Boot);

        // Panneaux triés, sans doublon, seulement ceux qui ont quelque chose.
        let ids: Vec<&str> = plan_.panels.iter().map(|p| p.panel.as_str()).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        prop_assert_eq!(&ids, &sorted);
        for panel in &plan_.panels {
            prop_assert!(!panel.files.is_empty() || !panel.actions.is_empty());
            let d = DESCRIPTORS.iter().find(|d| d.id == panel.panel).unwrap();
            prop_assert_eq!(panel.data_version, d.data_version);
        }

        // Secrets : identifiants dans le plan, valeurs jamais sérialisées.
        prop_assert_eq!(plan_.secrets.len(), plan.secrets.len());
        let json = serde_json::to_string(&plan.request()).unwrap();
        prop_assert!(!json.contains(SECRET));
        let debug = format!("{:?}", plan);
        prop_assert!(!debug.contains(SECRET));

        // Socle : index + import seulement si GLF-Apps/ est touché.
        let touches = specs.iter().any(|&(_, _, f, ..)| f);
        prop_assert_eq!(!plan_.wiring.is_empty(), touches);
    }
}

#[test]
fn a_panel_submitted_twice_is_refused() {
    let d = DESCRIPTORS[0];
    let err = assemble(
        vec![
            submission(d, RebuildMode::Switch, true, false, false),
            submission(d, RebuildMode::Boot, true, false, false),
        ],
        &DESCRIPTORS,
        &wiring_installer(),
        &TextEditor,
    )
    .unwrap_err();
    assert!(matches!(err, AssembleError::DuplicatePanel(_)), "{err:?}");
}

#[test]
fn file_outside_the_panel_directory_is_refused() {
    let d = DESCRIPTORS[0];
    let mut s = submission(d, RebuildMode::Switch, false, false, false);
    for path in [
        "customConfig/GLF-Apps/beta/beta.nix",
        "customConfig/GLF-Apps/default.nix",
        "configuration.nix",
        "customConfig/other.nix",
        "customConfig/GLF-Apps/alpha/unknown.nix",
    ] {
        s.contribution.files = vec![FileOp::Write {
            path: p(path),
            content: "{ }\n".into(),
            expected: ExpectedFile::Absent,
        }];
        let err = assemble(
            vec![s.clone()],
            &DESCRIPTORS,
            &wiring_installer(),
            &TextEditor,
        )
        .unwrap_err();
        assert!(
            matches!(err, AssembleError::NotAllowed(_)),
            "{path}: {err:?}"
        );
    }
}

#[test]
fn duplicate_secret_ids_are_refused() {
    let a = DESCRIPTORS[0];
    let mut s = submission(a, RebuildMode::None, false, true, true);
    let dup = s.contribution.secrets[0].clone();
    s.contribution.secrets.push(dup);
    let err = assemble(vec![s], &DESCRIPTORS, &wiring_installer(), &TextEditor).unwrap_err();
    assert!(matches!(err, AssembleError::DuplicateSecret(_)), "{err:?}");
}

#[test]
fn manual_import_blocks_glf_apps_writers_but_not_actions() {
    let d = DESCRIPTORS[0];
    let mut wiring = wiring_installer();
    wiring.custom_default = glfos_core::usecase::ReadFile::new(
        p("customConfig/default.nix"),
        Some(b"{ lib, ... }: lib.mkMerge [ { } ]\n".to_vec()),
    );
    let err = assemble(
        vec![submission(d, RebuildMode::Switch, true, false, false)],
        &DESCRIPTORS,
        &wiring,
        &TextEditor,
    )
    .unwrap_err();
    assert!(matches!(err, AssembleError::Wiring(_)), "{err:?}");
    // Une action seule ne touche pas GLF-Apps/ : pas bloquée.
    let plan = assemble(
        vec![submission(d, RebuildMode::None, false, true, false)],
        &DESCRIPTORS,
        &wiring,
        &TextEditor,
    )
    .unwrap();
    assert!(plan.plan.wiring.is_empty());
}
