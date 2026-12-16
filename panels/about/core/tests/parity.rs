//! Parité avec glf-customizer, partie À propos : nom de la machine
//! (`application/state.rs::hostname_is_validated_live_and_kept_when_unchecked`,
//! `domain/accounts.rs::hostname_matches_the_published_pattern`, scénarios
//! `hostname-*` d'apply-dry-run) et informations système en lecture seule.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;

use common::*;
use glfos_panel_about::hostname::domain::Problem;
use glfos_panel_about::shared::Reading;
use glfos_panel_api::{Availability, FileOp, PanelBackend, RebuildMode};
use glfos_panel_testkit::{insta, snapshot};

const VALID: &[&str] = &["a", "salon", "glf-laptop", "a1", "0a", "x-y-z"];

fn invalid() -> Vec<String> {
    let mut v: Vec<String> = [
        "", "-a", "a-", "A", "Glf-Host", "a_b", "a.b", "a b", "a\"b", "a\nb", "a\0b", "${x}", "é",
        "a;rm", "$(id)", "a/b",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    v.push("a".repeat(64));
    v
}

/// application/state.rs::hostname_is_validated_live_and_kept_when_unchecked
/// domain/accounts.rs::hostname_matches_the_published_pattern
#[test]
fn the_hostname_is_validated_live_with_the_catalog_pattern() {
    let mut b = load(&tree());
    for name in VALID {
        assert_eq!(b.features().hostname.choice().check(name), None, "{name}");
    }
    for name in invalid() {
        let p = b.features().hostname.choice().check(&name);
        assert!(p.is_some(), "{name:?} accepté");
        // La validation en direct n'a pas d'effet de bord.
        assert!(!b.has_pending_changes());
    }
    assert_eq!(b.features_mut().hostname.set(""), Some(Problem::Empty));
    assert!(matches!(
        b.features_mut().hostname.set("Glf-Host"),
        Some(Problem::Pattern)
    ));
    // Un nom refusé bloque l'application et n'écrit rien.
    assert!(b.validate().is_err());
    assert!(b.contribution().is_err());
    b.features_mut().hostname.forget_invalid();
    assert!(b.validate().is_ok());
}

#[test]
fn a_catalog_pattern_other_than_the_contract_locks_the_name() {
    let advanced = corpus_text("customizer-catalog/advanced.json")
        .replace("^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$", "^glf-[a-z0-9]+$");
    let t = tree().with_system_file("/etc/glf/customizer/advanced.json", advanced);
    let b = load(&t);
    // Un motif différent de celui du contrat : l'entrée est ignorée, le nom est verrouillé et rien n'est écrit.
    assert!(!b.features().hostname.choice().is_editable());
    assert!(b.contribution().unwrap().is_empty());
}

/// scénario hostname-set
#[test]
fn a_new_name_is_written_with_mkforce_in_the_persistent_region_only() {
    let t = tree();
    let mut b = load(&t);
    assert_eq!(b.features_mut().hostname.set("salon"), None);
    let c = b.contribution().unwrap();
    assert_eq!(c.rebuild, RebuildMode::Switch);
    assert!(region(&c).contains("networking.hostName = lib.mkForce \"salon\";"));
    // `configuration.nix` n'est jamais touché, ni aucun autre fichier que les deux attendus.
    let paths: Vec<_> = c
        .files
        .iter()
        .map(|o| o.path().as_str().to_owned())
        .collect();
    assert_eq!(paths, ["customized.nix", "glf-customizer-state.nix"]);
    let out = applied(&t, &c);
    assert_eq!(out.get_str("configuration.nix").unwrap(), CONFIGURATION);
    // Les comptes de la région sont recopiés.
    assert!(region(&c).contains("users.users.\"alice\""));
}

#[test]
fn the_written_nix_is_valid_for_nix() {
    for name in VALID {
        let t = tree();
        let mut b = load(&t);
        assert_eq!(b.features_mut().hostname.set(name), None);
        let out = applied(&t, &b.contribution().unwrap());
        let text = out.get_str(CUSTOMIZED).unwrap();
        glfos_customized::writer::analyze(&text).unwrap();
        if let Some(Err(e)) = nix_parse(&text) {
            panic!("{name}: nix-instantiate --parse refuse le fichier :\n{e}\n{text}");
        }
    }
}

/// nix-instantiate --parse (sans effet si l'outil manque).
fn nix_parse(text: &str) -> Option<Result<(), String>> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("nix-instantiate")
        .args(["--parse", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(text.as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    Some(if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    })
}

/// Le nom d'installation (configuration.nix) n'est pas écrit comme un choix.
#[test]
fn the_installed_name_is_not_written_as_a_choice() {
    let mut b = load(&tree_with(
        Some("customized/no-markers.nix"),
        Some("customizer-state/v1-without-advanced.nix"),
    ));
    // Le nom posé par configuration.nix est accepté tel quel (même hors motif) mais n'est pas un choix.
    assert_eq!(b.features_mut().hostname.set("GLF-OS"), None);
    assert!(!b.has_pending_changes());
    assert!(b.contribution().unwrap().is_empty());
}

#[test]
fn the_hostname_is_kept_when_the_advanced_mode_is_unchecked() {
    // Le nom enregistré se lit même quand la case est décochée : l'entrée est persistante.
    let b = load(&tree());
    assert_eq!(b.features().hostname.choice().stored(), Some("glf-laptop"));
    assert!(b.features().hostname.choice().is_editable());
    assert!(!b.has_pending_changes());
}

/// scénario hostname-refused-foreign-imports
#[test]
fn a_foreign_imports_attribute_blocks_the_hostname_with_a_message() {
    let t = tree_with(
        Some("customized/hand-edited-outside-region-foreign-imports.nix"),
        Some("customizer-state/v1-advanced-accounts-hostname.nix"),
    );
    let mut b = load(&t);
    assert_eq!(b.features_mut().hostname.set("salon"), None);
    let errors = b.validate().unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains("imports")),
        "{errors:?}"
    );
    assert!(b.contribution().is_err());
    assert_eq!(
        t.get_str(CUSTOMIZED).unwrap(),
        corpus_text("customized/hand-edited-outside-region-foreign-imports.nix")
    );
}

#[test]
fn a_future_state_locks_the_name_without_degrading_the_panel() {
    let t = tree_with(
        Some("customized/glf-customizer-0.3-persistent-hostname-accounts.nix"),
        Some("customizer-state/v2-future-format.nix"),
    );
    let mut b = load(&t);
    assert_eq!(b.availability(), Availability::Available);
    assert!(!b.features().hostname.choice().is_editable());
    assert!(b.features().hostname.choice().locked_reason().is_some());
    assert!(!b.health().is_empty());
    let _ = b.features_mut().hostname.set("salon");
    assert!(b.contribution().map(|c| c.is_empty()).unwrap_or(true));
}

#[test]
fn without_the_hostname_entry_the_name_is_locked() {
    let t = tree().with_system_file(
        "/etc/glf/customizer/advanced.json",
        corpus_text("customizer-catalog/advanced.json")
            .replace("\"type\": \"text\"", "\"type\": \"quantum\""),
    );
    let b = load(&t);
    assert!(!b.features().hostname.choice().is_editable());
    assert!(b.features().hostname.choice().entry_id().is_none());
}

#[test]
fn discard_returns_to_the_loaded_name() {
    let mut b = load(&tree());
    b.features_mut().hostname.set("salon");
    assert!(b.has_pending_changes());
    b.discard();
    assert!(!b.has_pending_changes());
    assert_eq!(b.features().hostname.choice().shown(), Some("glf-laptop"));
}

#[test]
fn applied_name_is_read_back_and_nothing_remains_to_apply() {
    let t = tree();
    let mut b = load(&t);
    b.features_mut().hostname.set("salon");
    let out = applied(&t, &b.contribution().unwrap());
    let again = load(&out);
    assert_eq!(again.features().hostname.choice().stored(), Some("salon"));
    assert!(!again.has_pending_changes());
    assert!(again.contribution().unwrap().is_empty());
}

#[test]
fn a_fresh_system_creates_both_files() {
    let t = tree_with(None, None);
    let mut b = load(&t);
    b.features_mut().hostname.set("salon");
    let c = b.contribution().unwrap();
    assert!(c
        .files
        .iter()
        .all(|o| matches!(o, FileOp::EditKeys { .. } | FileOp::Write { .. })));
    let out = applied(&t, &c);
    glfos_customized::writer::analyze(&out.get_str(CUSTOMIZED).unwrap()).unwrap();
    assert!(out.get_str(STATE).unwrap().contains("salon"));
}

// ---------- informations système ----------

#[test]
fn system_information_is_read_from_os_release_and_the_flake() {
    let b = load(&tree());
    let info = b.features().system_info.info().unwrap();
    assert_eq!(info.system, Reading::Known("GLF-OS (Rising) 26.11".into()));
    assert_eq!(info.version, Reading::Known("26.11".into()));
    assert_eq!(info.build, Reading::Known("26.11.20261202.ddb397f".into()));
    assert_eq!(info.channel, Reading::Known("main".into()));
    assert_eq!(info.desktop, Reading::Known("plasma".into()));
    // Informations en lecture seule : aucune modification en attente, rien à écrire.
    assert!(!b.has_pending_changes());
}

#[test]
fn a_missing_information_is_unknown_never_empty() {
    let t = tree().without("flake.nix");
    let mut ports = glfos_panel_testkit::TestPorts::with_tree(&t);
    let _ = &mut ports;
    let b = load(&t);
    let info = b.features().system_info.info().unwrap();
    for r in [
        &info.system,
        &info.version,
        &info.build,
        &info.channel,
        &info.generation,
        &info.desktop,
    ] {
        if let Reading::Known(v) = r {
            assert!(!v.trim().is_empty());
        }
    }
    assert!(matches!(info.generation, Reading::Unavailable(_)));
    // Chaque information inconnue est signalée par `health()`.
    assert!(!b.health().is_empty());
}

#[test]
fn an_os_release_without_fields_gives_unknown_fields() {
    let t = tree().with_system_file("/etc/os-release", "NAME=GLF-OS\n");
    let b = load(&t);
    let info = b.features().system_info.info().unwrap();
    assert!(matches!(info.version, Reading::Unavailable(_)));
    assert!(matches!(info.build, Reading::Unavailable(_)));
}

#[test]
fn a_read_failure_degrades_instead_of_emptying() {
    let mut b = load(&tree());
    b.on_load_failed(glfos_panel_api::PanelError::Read {
        path: "/etc/os-release".into(),
        message: "denied".into(),
    });
    assert!(matches!(b.availability(), Availability::Degraded(_)));
    assert!(b.features().system_info.info().is_none());
}

#[test]
fn snapshot_of_the_files_written() {
    snapshot::settings().bind(|| {
        let t = tree();
        let mut b = load(&t);
        b.features_mut().hostname.set("salon");
        let out = applied(&t, &b.contribution().unwrap());
        insta::assert_snapshot!(
            "customized-after-hostname",
            out.get_str(CUSTOMIZED).unwrap()
        );
        insta::assert_snapshot!("state-after-hostname", out.get_str(STATE).unwrap());
    });
}

/// Deux panneaux, un plan : À propos et une opération de Personnalisation sur
/// `glf-customizer-state.nix` (même `expected`) s'appliquent ensemble.
#[test]
fn two_panels_edit_the_state_file_in_one_plan() {
    use glfos_panel_api::{KeyValue, StateSection};
    let t = tree();
    let mut b = load(&t);
    b.features_mut().hostname.set("salon");
    let mut c = b.contribution().unwrap();
    let expected = c
        .files
        .iter()
        .find_map(|o| match o {
            FileOp::EditKeys { expected, .. } => Some(expected.clone()),
            _ => None,
        })
        .expect("EditKeys de À propos");
    assert!(!c.files.iter().any(|o| matches!(
        o,
        FileOp::Write { path, .. } if path.as_str() == STATE
    )));
    let path = c
        .files
        .iter()
        .find(|o| matches!(o, FileOp::EditKeys { .. }))
        .map(|o| o.path().clone())
        .unwrap();
    c.files.push(FileOp::EditKeys {
        path,
        section: StateSection::Overrides,
        set: [("office.enable".to_owned(), KeyValue::Bool(true))].into(),
        remove: vec![],
        expected,
    });
    let state = applied(&t, &c).get_str(STATE).unwrap();
    assert!(state.contains("\"hostname\" = \"salon\";"), "{state}");
    assert!(state.contains("\"office.enable\" = true;"), "{state}");
    assert!(state.contains("\"gaming.enable\" = true;"), "{state}");
    assert!(
        state.contains("\"plymouth-theme\" = \"rising\";"),
        "{state}"
    );
}
