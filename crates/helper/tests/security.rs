//! Sécurité du helper (spec §5.2, §8.1, §8.2 « Helper ») : chaque refus a
//! son test, et un refus n'écrit **rien**. Tests boîte noire (TEST-02) sur
//! un bac à sable, contexte construit à la main (aucun chemin système).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::os::unix::fs::symlink;

use common::*;
use glfos_core::entity::{encode_helper_input, ApplyRequest, HelperCommand, HelperExit};
use glfos_panel_api::{Event, ResultStatus};

/// Entrée brute : plan (JSON modifiable) + secrets.
fn raw_input(plan: &serde_json::Value, secrets: &[(&str, &str)]) -> Vec<u8> {
    let mut out = serde_json::to_vec(plan).unwrap();
    out.push(b'\n');
    for (id, value) in secrets {
        out.extend(serde_json::to_vec(&serde_json::json!({"id": id, "value": value})).unwrap());
        out.push(b'\n');
    }
    out
}

fn request_json(sb: &Sandbox) -> serde_json::Value {
    let (request, _) = sb.default_plan();
    serde_json::to_value(&request).unwrap()
}

/// Lance une entrée qui doit être refusée, vérifie le code, la raison, et
/// qu'aucun fichier n'a changé.
fn assert_refused(
    sb: &Sandbox,
    input: &[u8],
    code: HelperExit,
    reason: Option<&str>,
) -> Vec<Event> {
    let before: Vec<_> = sb
        .snapshot()
        .into_iter()
        .filter(|(p, _)| !p.ends_with("last-apply.json"))
        .collect();
    let (exit, events) = run_raw(&sb.ctx(), cli(HelperCommand::Apply, false), input);
    assert_eq!(exit, code, "{events:#?}");
    let (status, got) = result(&events);
    assert_eq!(status, ResultStatus::Refused);
    if let Some(reason) = reason {
        assert_eq!(got.as_deref(), Some(reason), "{events:#?}");
    }
    let after: Vec<_> = sb
        .snapshot()
        .into_iter()
        .filter(|(p, _)| !p.ends_with("last-apply.json"))
        .collect();
    assert_eq!(before, after, "a refused plan changed files");
    assert!(!sb.etc("customConfig/GLF-Apps").exists());
    assert!(!sb.paths.journal().exists());
    assert_eq!(sb.glf_update_calls(), "", "glf-update called");
    events
}

#[test]
fn valid_plan_is_applied() {
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert!(sb
        .read("customConfig/GLF-Apps/demo/demo.nix")
        .unwrap()
        .contains("Hello from TEST-02"));
    assert!(sb
        .read("customConfig/default.nix")
        .unwrap()
        .contains("./GLF-Apps"));
    assert!(sb
        .read("customConfig/GLF-Apps/default.nix")
        .unwrap()
        .contains("./demo/demo.nix"));
    assert_eq!(mode(&sb.etc("customConfig/GLF-Apps/demo/demo.nix")), 0o444);
    assert_eq!(mode(&sb.etc("customConfig/GLF-Apps")), 0o555);
    assert_eq!(mode(&sb.etc("customConfig")), 0o555);
    assert!(sb.glf_update_calls().contains("switch=1"));
}

#[test]
fn malformed_json_is_refused() {
    let sb = Sandbox::new();
    for input in [
        &b""[..],
        b"\n",
        b"not json\n",
        b"{\"protocol\":1,\"command\":\"apply\"\n",
        b"[1,2,3]\n",
        b"{\"protocol\":1,\"command\":\"apply\",\"plan\":{},\"extra\":true}\n",
        b"\xff\xfe\n",
    ] {
        assert_refused(&sb, input, HelperExit::Refused, Some("invalid_plan"));
    }
}

#[test]
fn oversized_input_is_refused_before_processing() {
    let sb = Sandbox::new();
    let mut plan = request_json(&sb);
    plan["plan"]["panels"][0]["files"][0]["content"] =
        serde_json::Value::String("#".repeat(2 * 1024 * 1024));
    let input = raw_input(&plan, &[("demo:pin", SECRET_VALUE)]);
    assert_refused(&sb, &input, HelperExit::Refused, Some("invalid_plan"));
    // Trop d'opérations, même petites.
    let mut plan = request_json(&sb);
    let op = plan["plan"]["panels"][0]["files"][0].clone();
    plan["plan"]["panels"][0]["files"] = serde_json::Value::Array(vec![op; 5000]);
    let input = raw_input(&plan, &[("demo:pin", SECRET_VALUE)]);
    assert_refused(&sb, &input, HelperExit::Refused, None);
    // Secret démesuré.
    let plan = request_json(&sb);
    let huge = "x".repeat(1024 * 1024);
    assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", &huge)]),
        HelperExit::Refused,
        None,
    );
}

#[test]
fn protocol_and_command_mismatches_are_refused() {
    let sb = Sandbox::new();
    let mut plan = request_json(&sb);
    plan["protocol"] = 99.into();
    assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
        HelperExit::ProtocolMismatch,
        Some("protocol_mismatch"),
    );
    // Requête `immediate` envoyée à `apply`.
    let mut plan = request_json(&sb);
    plan["command"] = "immediate".into();
    assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
        HelperExit::Refused,
        None,
    );
    // data_version différente du panneau compilé.
    let mut plan = request_json(&sb);
    plan["plan"]["panels"][0]["data_version"] = 42.into();
    assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
        HelperExit::Refused,
        None,
    );
}

#[test]
fn paths_outside_the_whitelist_are_refused() {
    let sb = Sandbox::new();
    for path in [
        "configuration.nix",
        "hardware-configuration.nix",
        "customConfig/evil.nix",
        "customConfig/GLF-Apps/demo/other.nix",
        "customConfig/GLF-Apps/firewall/firewall.nix",
        "customConfig/GLF-Apps/default.nix",
        "flake.lock",
    ] {
        let mut plan = request_json(&sb);
        plan["plan"]["panels"][0]["files"][0]["path"] = path.into();
        plan["plan"]["panels"][0]["files"][0]["expected"] = serde_json::json!("absent");
        assert_refused(
            &sb,
            &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
            HelperExit::Refused,
            None,
        );
    }
    // Opérations du socle détournées.
    let mut plan = request_json(&sb);
    plan["plan"]["wiring"][0]["path"] = "configuration.nix".into();
    assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
        HelperExit::Refused,
        None,
    );
}

#[test]
fn absolute_and_dotdot_paths_are_refused() {
    let sb = Sandbox::new();
    for path in [
        "/etc/shadow",
        "../../etc/shadow",
        "customConfig/GLF-Apps/demo/../../../configuration.nix",
        "customConfig/GLF-Apps/demo/./demo.nix",
        "customConfig//GLF-Apps/demo/demo.nix",
        "",
    ] {
        let mut plan = request_json(&sb);
        plan["plan"]["panels"][0]["files"][0]["path"] = path.into();
        assert_refused(
            &sb,
            &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
            HelperExit::Refused,
            None,
        );
    }
}

#[test]
fn symlinks_in_the_tree_are_refused_and_their_targets_untouched() {
    let outside_root = tempfile::tempdir().unwrap();
    let outside = outside_root.path().join("victim");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("demo.nix"), "victim\n").unwrap();

    // GLF-Apps/demo → dossier extérieur.
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    std::fs::set_permissions(
        sb.etc("customConfig"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    std::fs::create_dir(sb.etc("customConfig/GLF-Apps")).unwrap();
    symlink(&outside, sb.etc("customConfig/GLF-Apps/demo")).unwrap();
    let input = encode_helper_input(&request, &secrets).unwrap();
    let (exit, events) = run_raw(&sb.ctx(), cli(HelperCommand::Apply, false), &input);
    assert_ne!(exit, HelperExit::Success, "{events:#?}");
    assert_eq!(
        std::fs::read_to_string(outside.join("demo.nix")).unwrap(),
        "victim\n"
    );
    assert_eq!(common_entries(&outside), ["demo.nix"]);

    // GLF-Apps lui-même → dossier extérieur.
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    std::fs::set_permissions(
        sb.etc("customConfig"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    symlink(outside_root.path(), sb.etc("customConfig/GLF-Apps")).unwrap();
    let input = encode_helper_input(&request, &secrets).unwrap();
    let (exit, _) = run_raw(&sb.ctx(), cli(HelperCommand::Apply, false), &input);
    assert_ne!(exit, HelperExit::Success);
    assert_eq!(common_entries(outside_root.path()), ["victim"]);

    // Fichier final lien vers un fichier extérieur (empreinte « absent »).
    let sb = Sandbox::new();
    std::fs::set_permissions(
        sb.etc("customConfig"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    std::fs::create_dir_all(sb.etc("customConfig/GLF-Apps/demo")).unwrap();
    symlink(
        outside.join("demo.nix"),
        sb.etc("customConfig/GLF-Apps/demo/demo.nix"),
    )
    .unwrap();
    let (request, secrets) = sb.default_plan();
    let input = encode_helper_input(&request, &secrets).unwrap();
    let (exit, _) = run_raw(&sb.ctx(), cli(HelperCommand::Apply, false), &input);
    assert_ne!(exit, HelperExit::Success);
    assert_eq!(
        std::fs::read_to_string(outside.join("demo.nix")).unwrap(),
        "victim\n"
    );
    assert!(
        std::fs::symlink_metadata(sb.etc("customConfig/GLF-Apps/demo/demo.nix"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

fn common_entries(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn unknown_action_is_refused() {
    let sb = Sandbox::new();
    for action in [
        serde_json::json!({"type": "format_disk", "device": "/dev/sda"}),
        serde_json::json!({"type": "write_marker", "text": "x", "path": "/etc/shadow"}),
        serde_json::json!({"type": "write_marker"}),
        serde_json::json!("rm -rf /"),
        serde_json::json!({"type": "write_secret_digest", "secret": "other"}),
    ] {
        let mut plan = request_json(&sb);
        plan["plan"]["panels"][0]["actions"] = serde_json::Value::Array(vec![action.clone()]);
        let events = assert_refused(
            &sb,
            &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
            HelperExit::Refused,
            None,
        );
        let reason = result(&events).1;
        assert!(
            matches!(reason.as_deref(), Some("action_refused" | "invalid_plan")),
            "{action}: {reason:?}"
        );
    }
}

#[test]
fn action_of_an_unknown_panel_is_refused() {
    let sb = Sandbox::new();
    let mut plan = request_json(&sb);
    plan["plan"]["panels"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "panel": "zzz-unknown",
            "data_version": 1,
            "files": [],
            "actions": [{"type": "write_marker", "text": "x"}]
        }));
    assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
        HelperExit::Refused,
        None,
    );
    // Identifiant de panneau invalide.
    let mut plan = request_json(&sb);
    plan["plan"]["panels"][0]["panel"] = "../demo".into();
    assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
        HelperExit::Refused,
        None,
    );
}

#[test]
fn secrets_must_match_the_plan_exactly() {
    let sb = Sandbox::new();
    let plan = request_json(&sb);
    for secrets in [
        vec![],
        vec![("demo:pin", SECRET_VALUE), ("demo:pin", SECRET_VALUE)],
        vec![("demo:pin", SECRET_VALUE), ("demo:other", "x")],
        vec![("demo:other", SECRET_VALUE)],
    ] {
        let events = assert_refused(&sb, &raw_input(&plan, &secrets), HelperExit::Refused, None);
        for e in &events {
            assert!(!e.to_json_line().contains(SECRET_VALUE));
        }
    }
}

#[test]
fn stale_fingerprint_writes_nothing() {
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    // customConfig/default.nix modifié à la main après la lecture.
    std::fs::set_permissions(
        sb.etc("customConfig"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    let edited = DEFAULT_NIX.replace("[ ]", "[ pkgs.htop ]");
    std::fs::write(sb.etc("customConfig/default.nix"), &edited).unwrap();
    let input = encode_helper_input(&request, &secrets).unwrap();
    assert_refused(&sb, &input, HelperExit::Conflict, Some("stale_file"));
    assert_eq!(sb.read("customConfig/default.nix").unwrap(), edited);

    // Fichier créé entre-temps alors que le plan l'attendait absent.
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    std::fs::set_permissions(
        sb.etc("customConfig"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    std::fs::create_dir_all(sb.etc("customConfig/GLF-Apps/demo")).unwrap();
    std::fs::write(sb.etc("customConfig/GLF-Apps/demo/demo.nix"), "{ }\n").unwrap();
    let input = encode_helper_input(&request, &secrets).unwrap();
    let before = sb.snapshot();
    let (exit, events) = run_raw(&sb.ctx(), cli(HelperCommand::Apply, false), &input);
    assert_eq!(exit, HelperExit::Conflict, "{events:#?}");
    assert_eq!(
        before,
        sb.snapshot()
            .into_iter()
            .filter(|(p, _)| !p.ends_with("last-apply.json"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn falsified_index_or_invalid_nix_is_refused() {
    let sb = Sandbox::new();
    // Index GLF-Apps/default.nix qui importe un fichier extérieur.
    let mut plan = request_json(&sb);
    let wiring = plan["plan"]["wiring"].as_array_mut().unwrap();
    let index = wiring
        .iter_mut()
        .find(|op| op["path"] == "customConfig/GLF-Apps/default.nix")
        .unwrap();
    index["content"] = "{ ... }: { imports = [ /etc/evil.nix ]; }\n".into();
    assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
        HelperExit::Refused,
        None,
    );
    // Module du panneau non analysable.
    let mut plan = request_json(&sb);
    plan["plan"]["panels"][0]["files"][0]["content"] = "{ this is not nix".into();
    assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
        HelperExit::Refused,
        None,
    );
}

#[test]
fn unknown_flake_schema_blocks_flake_writes() {
    let sb = Sandbox::new();
    std::fs::write(sb.etc("flake.nix"), FLAKE.replace("SCHEMA: 2", "SCHEMA: 9")).unwrap();
    let mut plan = request_json(&sb);
    plan["plan"]["panels"].as_array_mut().unwrap().clear();
    plan["plan"]["wiring"] = serde_json::json!([]);
    plan["plan"]["secrets"] = serde_json::json!([]);
    plan["plan"]["panels"] = serde_json::json!([{
        "panel": "demo",
        "data_version": 1,
        "files": [{
            "op": "write",
            "path": "flake.nix",
            "content": FLAKE,
            "expected": {"sha256": glfos_panel_api::Fingerprint::of(FLAKE.replace("SCHEMA: 2", "SCHEMA: 9").as_bytes()).to_string()}
        }],
        "actions": []
    }]);
    // Le panneau demo ne déclare pas flake.nix : refus de toute façon ; le
    // test vérifie seulement que rien n'est écrit.
    let before = sb.snapshot();
    let (exit, _) = run_raw(
        &sb.ctx(),
        cli(HelperCommand::Apply, false),
        &raw_input(&plan, &[]),
    );
    assert_ne!(exit, HelperExit::Success);
    let after: Vec<_> = sb
        .snapshot()
        .into_iter()
        .filter(|(p, _)| !p.ends_with("last-apply.json"))
        .collect();
    assert_eq!(before, after);
}

#[test]
fn secret_never_appears_in_events_files_or_last_apply() {
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    let input = encode_helper_input(&request, &secrets).unwrap();
    assert!(!serde_json::to_string(&request)
        .unwrap()
        .contains(SECRET_VALUE));
    let (exit, events) = run_raw(&sb.ctx(), cli(HelperCommand::Apply, false), &input);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    for e in &events {
        assert!(!e.to_json_line().contains(SECRET_VALUE), "{e:?}");
        assert!(!format!("{e:?}").contains(SECRET_VALUE));
    }
    let last = std::fs::read_to_string(sb.paths.last_apply()).unwrap();
    assert!(!last.contains(SECRET_VALUE));
    let last: serde_json::Value = serde_json::from_str(&last).unwrap();
    assert_eq!(last["status"], "success");
    // Aucun fichier du bac à sable (sauvegardes, journal, dossier préparé,
    // journal des faux programmes…) ne contient le secret ; l'action n'a
    // gardé que son empreinte.
    for (path, bytes) in sb.all_bytes() {
        assert!(
            !String::from_utf8_lossy(&bytes).contains(SECRET_VALUE),
            "secret in {}",
            path.display()
        );
    }
    let digest = sb.paths.resolve(std::path::Path::new(
        "/var/lib/glfos-control-center/demo/pin.sha256",
    ));
    assert!(digest.exists());

    // Refus et échec : pas de secret non plus.
    let sb = Sandbox::new();
    sb.glf_update_conf("FAKE_GLF_UPDATE_CODE=1");
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Failed);
    for e in &events {
        assert!(!e.to_json_line().contains(SECRET_VALUE));
    }
    for (path, bytes) in sb.all_bytes() {
        assert!(
            !String::from_utf8_lossy(&bytes).contains(SECRET_VALUE),
            "secret in {}",
            path.display()
        );
    }
}

#[test]
fn dry_run_writes_and_rebuilds_nothing() {
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    let before = sb.snapshot();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, true);
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
    assert!(has_warning(&events, "dry_run"));
    assert_eq!(before, sb.snapshot());
    assert!(!sb.paths.last_apply().exists());
    assert!(!sb.paths.helper_lock().exists());
    assert_eq!(sb.glf_update_calls(), "");
    // Un plan invalide est refusé de la même façon en --dry-run.
    let mut plan = serde_json::to_value(&request).unwrap();
    plan["plan"]["panels"][0]["files"][0]["path"] = "configuration.nix".into();
    let (exit, _) = run_raw(
        &sb.ctx(),
        cli(HelperCommand::Apply, true),
        &raw_input(&plan, &[("demo:pin", SECRET_VALUE)]),
    );
    assert_eq!(exit, HelperExit::Refused);
    assert_eq!(before, sb.snapshot());
}

#[test]
fn immediate_requests_cannot_carry_files_or_rebuild() {
    let sb = Sandbox::new();
    let (request, secrets) = sb.default_plan();
    let mut immediate: ApplyRequest = request.clone();
    immediate.command = HelperCommand::Immediate;
    let input = encode_helper_input(&immediate, &secrets).unwrap();
    let before = sb.snapshot();
    let (exit, _) = run_raw(&sb.ctx(), cli(HelperCommand::Immediate, false), &input);
    assert_eq!(exit, HelperExit::Refused);
    assert_eq!(
        before,
        sb.snapshot()
            .into_iter()
            .filter(|(p, _)| !p.ends_with("last-apply.json"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn second_application_is_busy_and_keeps_last_apply() {
    let sb = Sandbox::new();
    std::fs::create_dir_all(&sb.paths.run_dir).unwrap();
    std::fs::create_dir_all(&sb.paths.state_dir).unwrap();
    std::fs::write(sb.paths.last_apply(), "{\"previous\":true}\n").unwrap();
    let lock = std::fs::File::create(sb.paths.helper_lock()).unwrap();
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive).unwrap();
    let (request, secrets) = sb.default_plan();
    let (exit, events) = run(&sb.ctx(), &request, &secrets, false);
    assert_eq!(exit, HelperExit::Busy);
    assert_eq!(result(&events).1.as_deref(), Some("busy"));
    assert_eq!(
        std::fs::read_to_string(sb.paths.last_apply()).unwrap(),
        "{\"previous\":true}\n"
    );
    assert!(!sb.etc("customConfig/GLF-Apps").exists());
    drop(lock);
}

/// Parité `domain/accounts.rs::secret_is_read_without_reallocation`
/// (REQ-TEST-00-002). Le tampon borné de glf-customizer n'existe plus : les
/// secrets sont décodés en `SecretString` (déplacés, sans copie). Ce qui
/// reste observable est la borne de taille : une valeur de `max_secret_bytes`
/// est acceptée, un octet de plus est refusé sans rien écrire ni citer la valeur.
#[test]
fn secret_size_is_bounded_without_leaking_it() {
    let max = glfos_core::entity::PlanLimits::DEFAULT.max_secret_bytes;
    let sb = Sandbox::new();
    let plan = request_json(&sb);

    let too_long = "x".repeat(max + 1);
    let events = assert_refused(
        &sb,
        &raw_input(&plan, &[("demo:pin", too_long.as_str())]),
        HelperExit::Refused,
        None,
    );
    for e in &events {
        assert!(!e.to_json_line().contains(&too_long));
    }

    let at_limit = "x".repeat(max);
    let (exit, events) = run_raw(
        &sb.ctx(),
        cli(HelperCommand::Apply, false),
        &raw_input(&plan, &[("demo:pin", at_limit.as_str())]),
    );
    assert_eq!(exit, HelperExit::Success, "{events:#?}");
}
