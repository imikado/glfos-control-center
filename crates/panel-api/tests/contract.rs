//! Contrat entre panneaux, interface et helper (spec §4.3, §4.4, §5.3) :
//! chemins `/etc/nixos`, empreintes, secrets, événements JSON Lines.
//! Tests boîte noire (TEST-02), sans dépendance de test ajoutée.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use glfos_panel_api::secrecy::SecretString;
use glfos_panel_api::{
    Event, ExpectedFile, Fingerprint, LogStream, NixosPath, ResultStatus, Secret, SecretId,
    SecretStore, WaitReason,
};

#[test]
fn nixos_path_rejects_escapes_and_odd_forms() {
    for bad in [
        "",
        "/etc/passwd",
        "..",
        "../x",
        "a/../b",
        "a/./b",
        "./a",
        "a//b",
        "a/",
        "a\\b",
        "a\nb",
        "a\rb",
        "a\0b",
        "a\u{7f}b",
        "a\u{85}b",
    ] {
        assert!(NixosPath::new(bad).is_err(), "{bad:?}");
        // Même filtre à la désérialisation (plan reçu par le helper).
        let json = serde_json::to_string(bad).unwrap();
        assert!(serde_json::from_str::<NixosPath>(&json).is_err(), "{bad:?}");
    }
    assert!(NixosPath::new("a".repeat(513)).is_err());
    assert!(NixosPath::new("a".repeat(512)).is_ok());
}

#[test]
fn nixos_path_accepts_ordinary_paths_and_round_trips() {
    for good in [
        "customConfig/default.nix",
        "customConfig/GLF-Apps/firewall/firewall.nix",
        "flake.nix",
        "..hidden",
        "a/...",
        "é/ünïcode.nix",
        "with space.nix",
    ] {
        let p = NixosPath::new(good).unwrap();
        assert_eq!(p.as_str(), good);
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<NixosPath>(&json).unwrap(), p);
    }
    let p = NixosPath::new("customConfig/GLF-Apps/demo/demo.nix").unwrap();
    assert!(p.is_under("customConfig/GLF-Apps"));
    assert!(p.is_under("customConfig/GLF-Apps/demo"));
    assert!(!p.is_under("customConfig/GLF"), "component prefix only");
    assert_eq!(p.components().count(), 4);
}

#[test]
fn fingerprints_are_lowercase_sha256() {
    let f = Fingerprint::of(b"");
    assert_eq!(
        f.as_str(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(Fingerprint::parse(f.as_str()).unwrap(), f);
    for bad in [
        "",
        "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855",
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b85",
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b8555",
        "g3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    ] {
        assert!(Fingerprint::parse(bad).is_err(), "{bad}");
        assert!(serde_json::from_str::<Fingerprint>(&format!("\"{bad}\"")).is_err());
    }
}

#[test]
fn expected_file_distinguishes_absent_and_empty() {
    let absent = ExpectedFile::from_content(None);
    let empty = ExpectedFile::from_content(Some(b""));
    assert!(absent.matches(None));
    assert!(!absent.matches(Some(b"")));
    assert!(empty.matches(Some(b"")));
    assert!(!empty.matches(None));
    assert!(!empty.matches(Some(b" ")));
    let json = serde_json::to_value(&empty).unwrap();
    assert_eq!(serde_json::from_value::<ExpectedFile>(json).unwrap(), empty);
}

#[test]
fn secret_ids_have_a_strict_form() {
    for good in ["demo:pin", "samba.user-1", "0", &"a".repeat(64)] {
        assert!(SecretId::new(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "Demo",
        ":pin",
        "-x",
        "a b",
        "a/b",
        "é",
        "a\n",
        &"a".repeat(65),
    ] {
        assert!(SecretId::new(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn secrets_never_appear_in_debug_output() {
    const VALUE: &str = "Tr3s-S3cret-Pin-4242";
    let secret = Secret::new(
        SecretId::new("demo:pin").unwrap(),
        SecretString::from(VALUE.to_owned()),
    );
    assert!(!format!("{secret:?}").contains(VALUE));
    assert!(!format!("{:?}", secret.clone()).contains(VALUE));
    let mut store = SecretStore::new();
    assert!(store.insert(secret.clone()));
    assert!(!store.insert(secret), "duplicate id refused");
    assert_eq!(store.len(), 1);
    assert!(!format!("{store:?}").contains(VALUE));
    assert!(format!("{store:?}").contains("demo:pin"));
}

fn sample_events() -> Vec<Event> {
    let nasty = "ligne\navec\r\u{1b}[31m ANSI \u{0} \"guillemets\" \u{2028} é 🦀".to_owned();
    vec![
        Event::Step {
            id: "write".into(),
            label: nasty.clone(),
        },
        Event::Log {
            stream: LogStream::Stdout,
            line: nasty.clone(),
        },
        Event::Log {
            stream: LogStream::Helper,
            line: String::new(),
        },
        Event::Waiting {
            reason: WaitReason::GlfUpdateRunning,
            since: Some(1_700_000_000),
            detail: Some(nasty.clone()),
        },
        Event::Waiting {
            reason: WaitReason::GlfUpdateRetry,
            since: None,
            detail: None,
        },
        Event::Warning {
            code: "action_failed".into(),
            message: nasty.clone(),
            panel: Some("demo".into()),
        },
        Event::Result {
            status: ResultStatus::Failure,
            reboot_required: true,
            reason: Some("rebuild_failed".into()),
            message: Some(nasty),
        },
    ]
}

/// JSON Lines : un événement = une ligne, quel que soit son texte, relue à
/// l'identique.
#[test]
fn events_are_single_json_lines_and_round_trip() {
    for event in sample_events() {
        let line = event.to_json_line();
        assert!(!line.contains('\n') && !line.contains('\r'), "{line}");
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert!(value["type"].is_string());
        assert_eq!(Event::from_json_line(&line).unwrap(), event);
    }
}

#[test]
fn event_parsing_is_strict() {
    for bad in [
        r#"{"type":"step","id":"x","label":"y","extra":1}"#,
        r#"{"type":"explode"}"#,
        r#"{"id":"x","label":"y"}"#,
        r#"{"type":"result","status":"maybe","reboot_required":false}"#,
        r#"{"type":"waiting","reason":"coffee"}"#,
        r#"{"type":"log","stream":"stdout"}"#,
        "",
        "not json",
    ] {
        assert!(Event::from_json_line(bad).is_err(), "{bad}");
    }
    // Champs optionnels absents acceptés.
    let e =
        Event::from_json_line(r#"{"type":"result","status":"success","reboot_required":false}"#)
            .unwrap();
    assert!(matches!(
        e,
        Event::Result {
            status: ResultStatus::Success,
            reason: None,
            message: None,
            ..
        }
    ));
}

/// Valeurs documentées dans `docs/protocol/events.md`.
#[test]
fn wire_names_match_the_protocol_document() {
    let doc = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/protocol/events.md"),
    )
    .unwrap();
    for event in sample_events() {
        let value = serde_json::to_value(&event).unwrap();
        for field in ["type", "stream", "reason", "status"] {
            if let Some(name) = value[field].as_str() {
                if field == "reason" && value["type"] == "result" {
                    continue;
                }
                assert!(doc.contains(&format!("`{name}`")), "{field} {name}");
            }
        }
    }
}
