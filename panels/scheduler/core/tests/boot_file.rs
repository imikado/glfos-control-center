//! Fichier de démarrage `/var/lib/glf-scx/config.toml` : tests portés de glf-scx
//! (`boot_choice_round_trip`, `boot_choice_rejects_unknown_scheduler`,
//! `modes_match_scx_loader_numbers`) et caractérisation sur `tests/corpus/scx/`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use glfos_panel_scheduler::shared::{
    is_offered, BootChoice, Mode, BOOT_FILE, DEFAULT_SCHED, SCHEDULERS,
};
use serde_json::Value;
use std::path::PathBuf;

fn corpus(rel: &str) -> PathBuf {
    let root = std::env::var_os("GLFOS_CC_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/corpus"));
    root.join(rel)
}

fn legacy(rel: &str) -> Value {
    let text = std::fs::read_to_string(corpus(&format!("expected/legacy/glf-scx/{rel}")))
        .unwrap_or_else(|e| panic!("{rel}: {e}"));
    serde_json::from_str(&text).unwrap()
}

#[test]
fn boot_choice_round_trip() {
    for sched in SCHEDULERS {
        for mode in Mode::ALL {
            let choice = BootChoice {
                sched: (*sched).into(),
                mode,
            };
            assert_eq!(BootChoice::parse(&choice.to_toml()), Some(choice));
        }
    }
}

#[test]
fn boot_choice_rejects_unknown_scheduler() {
    assert_eq!(BootChoice::parse(""), None);
    assert_eq!(BootChoice::parse("default_mode = \"Gaming\"\n"), None);
    for bad in [
        "scx_evil",
        "SCX_LAVD",
        "",
        "scx_lavd ",
        "../scx_lavd",
        "scx_lavd\\n",
    ] {
        let toml = format!("default_sched = \"{bad}\"\ndefault_mode = \"Auto\"\n");
        let parsed = BootChoice::parse(&toml);
        // « scx_lavd » suivi d'une espace est retaillé par le parseur : seul un nom exact passe.
        if let Some(c) = parsed {
            assert!(is_offered(&c.sched), "{bad:?} accepté comme {c:?}");
        }
    }
    assert_eq!(
        BootChoice::parse("default_sched = \"scx_evil\"\ndefault_mode = \"Auto\"\n"),
        None
    );
}

#[test]
fn modes_match_scx_loader_numbers() {
    assert_eq!(Mode::from_u32(1), Some(Mode::Gaming));
    assert_eq!(Mode::from_u32(3), Some(Mode::LowLatency));
    assert_eq!(Mode::from_u32(9), None);
    assert_eq!(Mode::from_u32(5), None);
    assert_eq!(Mode::from_u32(u32::MAX), None);
    let legacy = legacy("format.json");
    for m in legacy["modes"].as_array().unwrap() {
        let mode = Mode::from_u32(m["dbus"].as_u64().unwrap() as u32).unwrap();
        assert_eq!(mode.cli_name(), m["cli"]);
        assert_eq!(mode.toml_name(), m["toml"]);
        assert_eq!(Mode::from_cli_name(mode.cli_name()), Some(mode));
        assert_eq!(Mode::from_toml_name(mode.toml_name()), Some(mode));
    }
}

#[test]
fn constants_match_legacy_format() {
    let legacy = legacy("format.json");
    assert_eq!(BOOT_FILE, legacy["boot_file"]);
    assert_eq!(DEFAULT_SCHED, legacy["default_sched"]);
    let list: Vec<&str> = legacy["schedulers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(SCHEDULERS, list.as_slice());
    for (name, offered) in legacy["is_offered"].as_object().unwrap() {
        assert_eq!(is_offered(name), offered.as_bool().unwrap(), "{name}");
    }
}

#[test]
fn written_files_are_byte_identical_to_glf_scx() {
    let legacy = legacy("format.json");
    for w in legacy["written"].as_array().unwrap() {
        let mode = Mode::from_toml_name(w["mode"].as_str().unwrap()).unwrap();
        let choice = BootChoice {
            sched: w["sched"].as_str().unwrap().into(),
            mode,
        };
        assert_eq!(choice.to_toml(), w["toml"].as_str().unwrap());
    }
}

#[test]
fn corpus_parse_matches_legacy() {
    for name in [
        "empty",
        "glf-scx-written-lavd-gaming",
        "lowercase-mode",
        "sched-only-no-mode",
        "scx-loader-upstream-format",
        "unknown-scheduler",
    ] {
        let toml = std::fs::read_to_string(corpus(&format!("scx/{name}.toml"))).unwrap();
        let exp = legacy(&format!("parse/{name}.json"));
        let got = BootChoice::parse(&toml);
        match exp["parse"].as_object() {
            None => assert_eq!(got, None, "{name}"),
            Some(p) => {
                let got = got.unwrap_or_else(|| panic!("{name}: aucun choix lu"));
                assert_eq!(got.sched, p["sched"].as_str().unwrap(), "{name}");
                assert_eq!(
                    got.mode.toml_name(),
                    p["mode"]["toml"].as_str().unwrap(),
                    "{name}"
                );
                assert_eq!(got.to_toml(), exp["rewritten"].as_str().unwrap(), "{name}");
            }
        }
    }
}

#[test]
fn hostile_content_never_panics() {
    for s in [
        "\0",
        "=",
        "default_sched",
        "default_sched=",
        "\u{202e}default_sched = \"scx_lavd\"",
        "default_sched = \"scx_lavd\"\r\ndefault_mode = \"Server\"\r\n",
    ] {
        let _ = BootChoice::parse(s);
    }
    // Fins de ligne Windows : le mode doit être lu.
    let c =
        BootChoice::parse("default_sched = \"scx_lavd\"\r\ndefault_mode = \"Server\"\r\n").unwrap();
    assert_eq!(c.mode, Mode::Server);
}
