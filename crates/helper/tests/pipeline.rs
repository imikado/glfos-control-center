//! Pipeline d'application complet (spec §5.1, §5.5, §5.8, §5.9, §8.2
//! « Pipeline ») avec le faux glf-update de `tests/fixtures/bin/` : chaque
//! code de sortie, transaction et restauration, coexistence avec un
//! glf-update en cours (vrai `flock`, détecté par `/proc/locks`), repli
//! `nixos-rebuild`, rotation des sauvegardes. Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::fs::File;
use std::time::{Duration, Instant};

use common::*;
use glfos_core::entity::HelperExit;
use glfos_panel_api::ResultStatus;
use rustix::fs::FlockOperation;

/// État de départ du bac à sable (fichiers de `/etc/nixos`).
fn assert_original(sb: &Sandbox) {
    assert_eq!(
        sb.read("customConfig/default.nix").as_deref(),
        Some(DEFAULT_NIX)
    );
    assert_eq!(sb.read("customized.nix").as_deref(), Some(CUSTOMIZED));
    assert_eq!(sb.read("flake.nix").as_deref(), Some(FLAKE));
    assert!(!sb.etc("customConfig/GLF-Apps/demo/demo.nix").exists());
    assert!(!sb.paths.journal().exists());
    assert_eq!(mode(&sb.etc("customConfig")), 0o555);
}

fn assert_applied(sb: &Sandbox) {
    assert!(sb
        .read("customConfig/GLF-Apps/demo/demo.nix")
        .unwrap()
        .contains("Hello from TEST-02"));
    assert!(sb
        .read("customConfig/default.nix")
        .unwrap()
        .contains("./GLF-Apps"));
    assert!(!sb.paths.journal().exists());
}

fn staging_is_empty(sb: &Sandbox) -> bool {
    std::fs::read_dir(&sb.paths.staging_root)
        .map(|d| d.count() == 0)
        .unwrap_or(true)
}

fn marker(sb: &Sandbox) -> Option<String> {
    std::fs::read_to_string(sb.paths.resolve(std::path::Path::new(
        "/var/lib/glfos-control-center/demo/marker",
    )))
    .ok()
}

fn last_apply(sb: &Sandbox) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(sb.paths.last_apply()).unwrap()).unwrap()
}

#[test]
fn code_0_commits_the_transaction_and_runs_after_rebuild_actions() {
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert_applied(&sb);
    assert_eq!(marker(&sb).as_deref(), Some("applied\n"));
    // Dossier préparé conforme pour glf-update, puis supprimé.
    let calls = sb.glf_update_calls();
    assert!(
        calls.contains("staged customized.nix glf-customizer-state.nix"),
        "{calls}"
    );
    assert!(calls.contains("result 0"));
    assert!(staging_is_empty(&sb));
    // Étapes dans l'ordre de §5.1.
    let steps: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            glfos_panel_api::Event::Step { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    let order = [
        "validate",
        "pre_evaluate",
        "wait_update",
        "write",
        "stage",
        "rebuild",
        "actions",
    ];
    let mut it = steps.iter();
    for s in order {
        assert!(
            it.any(|x| x == s),
            "step {s} missing or out of order: {steps:?}"
        );
    }
    // Sortie de glf-update relayée.
    assert!(events.iter().any(|e| matches!(e,
        glfos_panel_api::Event::Log { line, .. } if line.contains("building the system configuration"))));
    let last = last_apply(&sb);
    assert_eq!(last["status"], "success");
    assert_eq!(last["exit_code"], 0);
    assert_eq!(last["panels"], serde_json::json!(["demo"]));
}

#[test]
fn code_1_restores_our_files() {
    let sb = Sandbox::new();
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=1");
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Failed, "{events:#?}");
    assert_eq!(
        result(&events),
        (ResultStatus::Failure, Some("rebuild_failed".into()))
    );
    assert_original(&sb);
    assert!(
        !sb.etc("customConfig/GLF-Apps").exists(),
        "created directories removed"
    );
    assert!(marker(&sb).is_none(), "no after-rebuild action on failure");
    assert!(staging_is_empty(&sb));
    assert_eq!(last_apply(&sb)["status"], "failure");
    // Les modifications peuvent être réappliquées telles quelles (§5.8).
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=0");
    let (exit, _) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success);
    assert_applied(&sb);
}

#[test]
fn code_2_staging_refused_restores_our_files() {
    let sb = Sandbox::new();
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=2");
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Failed, "{events:#?}");
    assert_eq!(result(&events).1.as_deref(), Some("staging_refused"));
    assert_original(&sb);
}

#[test]
fn staged_directory_passes_the_real_glf_update_checks() {
    // Le faux glf-update reproduit _validate_staged_directory : un code 0
    // prouve que le dossier préparé du helper est accepté (0700, enfant
    // direct de /run/glf-customizer, fichiers attendus seulement).
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    let (exit, _) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success);
    assert!(!sb.glf_update_calls().contains("staged-refused"));
}

#[test]
fn code_76_asks_to_retry() {
    let sb = Sandbox::new();
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=76");
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::RetryNeeded, "{events:#?}");
    assert_eq!(
        result(&events),
        (ResultStatus::Failure, Some("retry_needed".into()))
    );
    assert!(!sb.paths.journal().exists());
}

#[test]
fn other_codes_crash_and_cut_output() {
    // Code inconnu : échec, fichiers restaurés.
    let sb = Sandbox::new();
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=42");
    let (request, secrets) = sb.default_plan();
    let (exit, _) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Failed);
    assert_original(&sb);

    // glf-update tué par un signal : échec, nos fichiers restaurés.
    let sb = Sandbox::new();
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=crash");
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Failed, "{events:#?}");
    assert_eq!(
        sb.read("customConfig/default.nix").as_deref(),
        Some(DEFAULT_NIX)
    );
    assert!(!sb.paths.journal().exists());

    // Sortie coupée puis code 0 : succès.
    let sb = Sandbox::new();
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=cut");
    let (request, secrets) = sb.default_plan();
    let (exit, _) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success);
    assert_applied(&sb);
}

/// §5.9 : verrou tenu **avant** nos écritures → attente (`waiting`), rien
/// n'est écrit pendant l'attente, puis reprise quand il est relâché.
#[test]
fn held_lock_is_awaited_then_application_resumes() {
    skip_unless_locks_visible!(false);
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    let lock = File::create(&sb.paths.glf_update_lock).unwrap();
    rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive).unwrap();
    let paths = sb.paths.clone();
    let releaser = std::thread::spawn(move || {
        // Pendant l'attente, rien n'est encore écrit. Tenu assez longtemps pour
        // que la validation (vrai nix-instantiate) finisse avant, même chargé.
        std::thread::sleep(Duration::from_millis(2500));
        let untouched =
            !paths.etc_nixos.join("customConfig/GLF-Apps").exists() && !paths.journal().exists();
        drop(lock);
        untouched
    });
    let start = Instant::now();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert!(releaser.join().unwrap(), "files written while waiting");
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert!(start.elapsed() >= Duration::from_millis(2400));
    assert!(has_waiting(&events, "glf_update_running"));
    assert_applied(&sb);
}

#[test]
fn lock_held_longer_than_the_limit_is_a_wait_timeout() {
    skip_unless_locks_visible!(false);
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    let lock = File::create(&sb.paths.glf_update_lock).unwrap();
    rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive).unwrap();
    let settings = glfos_helper::Settings {
        wait_limit: Duration::from_millis(300),
        ..sb.settings()
    };
    let (exit, events) = run(&sb.ctx_with(settings), &request, &secrets, false);
    assert_eq!(exit, HelperExit::WaitTimeout, "{events:#?}");
    assert_eq!(
        result(&events),
        (ResultStatus::Refused, Some("wait_timeout".into()))
    );
    assert_original(&sb);
    assert_eq!(sb.glf_update_calls(), "");
    drop(lock);
}

/// §5.9 : glf-update répond `75` **après** nos écritures → fichiers gardés,
/// attente, nouvelle tentative de l'étape 12.
#[test]
fn code_75_after_writing_keeps_files_and_retries() {
    let sb = Sandbox::new();
    sb.glf_update_codes(&["75", "75", "0"]);
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert!(has_waiting(&events, "glf_update_retry"));
    assert_eq!(sb.glf_update_calls().matches("code ").count(), 3);
    assert_applied(&sb);
    // Une seule sauvegarde : les fichiers n'ont pas été réécrits ni restaurés.
    assert_eq!(
        std::fs::read_dir(sb.paths.backups_dir()).unwrap().count(),
        1
    );
}

/// Un vrai glf-update tient son verrou au moment de notre appel : notre
/// appel reçoit `75` du faux glf-update (vrai flock), le helper attend la
/// fin et relance.
#[test]
fn real_lock_taken_between_writing_and_calling_is_retried() {
    skip_unless_locks_visible!(false);
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    // Verrou pris par un autre processus juste après la vérification de
    // l'étape 9 : simulé en le prenant pendant l'étape `stage` grâce à un
    // faux glf-update qui dort, lancé dès que le journal existe.
    let paths = sb.paths.clone();
    let holder = std::thread::spawn(move || {
        let start = Instant::now();
        while !paths.journal().exists() {
            if start.elapsed() > Duration::from_secs(20) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let lock = File::create(&paths.glf_update_lock).unwrap();
        rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive).unwrap();
        std::thread::sleep(Duration::from_millis(800));
        drop(lock);
        true
    });
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    let took = holder.join().unwrap();
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert_applied(&sb);
    if took && sb.glf_update_calls().contains("result 75") {
        assert!(has_waiting(&events, "glf_update_retry"));
    }
}

#[test]
fn fallback_nixos_rebuild_when_customizer_files_are_missing() {
    let sb = Sandbox::new();
    std::fs::remove_file(sb.etc("customized.nix")).unwrap();
    std::fs::remove_file(sb.etc("glf-customizer-state.nix")).unwrap();
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert!(has_warning(&events, "fallback_rebuild"));
    assert_eq!(sb.glf_update_calls(), "", "glf-update must not be called");
    let calls = sb.nixos_rebuild_calls();
    assert!(calls.starts_with("switch "), "{calls}");
    assert!(calls.contains("--flake"), "{calls}");
    assert!(calls.contains("GLF-OS"), "{calls}");
    assert_applied(&sb);
    // Le verrou de glf-update a été tenu puis relâché (§5.5).
    assert!(sb.paths.glf_update_lock.exists());
    let free = File::create(&sb.paths.glf_update_lock).unwrap();
    assert!(rustix::fs::flock(&free, FlockOperation::NonBlockingLockExclusive).is_ok());
}

#[test]
fn fallback_when_glf_update_is_missing_and_failure_restores() {
    let sb = Sandbox::new();
    std::fs::remove_file(&sb.paths.glf_update).unwrap();
    sb.nixos_rebuild_conf("FAKE_NIXOS_REBUILD_CODE=1");
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Failed, "{events:#?}");
    assert!(has_warning(&events, "fallback_rebuild"));
    assert_original(&sb);
}

#[test]
fn fallback_when_glf_update_lacks_apply_config() {
    let sb = Sandbox::new();
    sb.glf_update_conf("FAKE_GLF_UPDATE_CAPABILITIES=other=1");
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert!(has_warning(&events, "fallback_rebuild"));
    assert!(!sb.nixos_rebuild_calls().is_empty());
}

#[test]
fn backups_are_rotated_to_the_last_ten() {
    let sb = Sandbox::new();
    for i in 0..12 {
        let (request, secrets) =
            sb.plan(sb.demo_contribution(&format!("Message number {i}"), vec![], false));
        let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
        assert_eq!(exit, HelperExit::Success, "{i}: {events:#?}");
    }
    assert_eq!(
        std::fs::read_dir(sb.paths.backups_dir()).unwrap().count(),
        10
    );
    assert_eq!(mode(&sb.paths.backups_dir()), 0o700);
    assert!(sb
        .read("customConfig/GLF-Apps/demo/demo.nix")
        .unwrap()
        .contains("Message number 11"));
}

#[test]
fn boot_mode_reports_reboot_required() {
    let sb = Sandbox::new();
    let mut contribution = sb.demo_contribution("Boot please", vec![], false);
    contribution.rebuild = glfos_panel_api::RebuildMode::Boot;
    let (request, secrets) = sb.plan(contribution);
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success);
    assert!(matches!(
        events.last(),
        Some(glfos_panel_api::Event::Result {
            reboot_required: true,
            ..
        })
    ));
    assert!(sb.glf_update_calls().contains("switch=0"));
    assert_eq!(last_apply(&sb)["reboot_required"], true);
}

#[test]
fn failed_after_rebuild_action_is_a_warning_not_a_rollback() {
    let sb = Sandbox::new();
    // Le dossier des actions est un fichier : l'action échoue.
    std::fs::create_dir_all(&sb.paths.state_dir).unwrap();
    std::fs::write(sb.paths.state_dir.join("demo"), "not a directory").unwrap();
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert!(has_warning(&events, "action_failed"));
    assert_applied(&sb);
    let last = last_apply(&sb);
    assert!(!last["warnings"].as_array().unwrap().is_empty());
}
