//! Validations 1-65535, doublons, noms, interfaces ; catalogue des presets contre
//! `expected/legacy/.../presets.json`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use std::path::PathBuf;

use glfos_panel_firewall::presets::domain::{catalog, recognize};
use glfos_panel_firewall::rules::domain::{validate_against, validate_rule, MAX_NAME_LEN};
use glfos_panel_firewall::shared::{parse_port_list, PortSpec, Protocol, Rule};
use serde_json::Value;

fn rule(name: &str, p: Protocol, ports: PortSpec) -> Rule {
    Rule::new(name, p, ports)
}

#[test]
fn port_bounds() {
    assert!(PortSpec::Single(0).check().is_err());
    assert!(PortSpec::Single(1).check().is_ok());
    assert!(PortSpec::Single(65535).check().is_ok());
    assert!(PortSpec::Range(0, 10).check().is_err());
    assert!(PortSpec::Range(10, 10).check().is_err());
    assert!(PortSpec::Range(11, 10).check().is_err());
    assert!(PortSpec::Range(1, 65535).check().is_ok());
    assert!(PortSpec::Multiple(vec![]).check().is_err());
    assert!(PortSpec::Multiple(vec![80, 0]).check().is_err());
    assert!(PortSpec::Multiple(vec![80, 443]).check().is_ok());
}

#[test]
fn port_list_parsing() {
    assert_eq!(
        parse_port_list("80, 443 8080").unwrap(),
        vec![80, 443, 8080]
    );
    for bad in [
        "",
        " ",
        "0",
        "65536",
        "-1",
        "abc",
        "80,x",
        "99999999999",
        "1.5",
    ] {
        assert!(parse_port_list(bad).is_err(), "{bad:?}");
    }
    assert_eq!(parse_port_list("65535").unwrap(), vec![65535]);
}

#[test]
fn from_list_dedupes_and_collapses() {
    assert_eq!(PortSpec::from_list(&[]), None);
    assert_eq!(PortSpec::from_list(&[22, 22]), Some(PortSpec::Single(22)));
    assert_eq!(
        PortSpec::from_list(&[80, 443, 80]),
        Some(PortSpec::Multiple(vec![80, 443]))
    );
}

#[test]
fn key_round_trip() {
    for spec in [
        PortSpec::Single(22),
        PortSpec::Range(1, 65535),
        PortSpec::Multiple(vec![80, 443, 8080]),
    ] {
        assert_eq!(PortSpec::parse_key(&spec.key()), Some(spec));
    }
    assert_eq!(PortSpec::parse_key("x"), None);
    assert_eq!(PortSpec::parse_key("1-"), None);
}

#[test]
fn name_rules() {
    assert!(validate_rule(&rule("", Protocol::Tcp, PortSpec::Single(22))).is_err());
    assert!(validate_rule(&rule("   ", Protocol::Tcp, PortSpec::Single(22))).is_err());
    assert!(validate_rule(&rule("ok", Protocol::Tcp, PortSpec::Single(22))).is_ok());
    let long = "x".repeat(MAX_NAME_LEN + 1);
    let _ = validate_rule(&rule(&long, Protocol::Tcp, PortSpec::Single(22)));
    // Nom hostile : jamais de panique ; accepté ou refusé, jamais écrit tel quel en Nix (cf. generate).
    for n in ["a\nb", "${x}", "''", "\"", "\\", "é : ü #", "\0"] {
        let _ = validate_rule(&rule(n, Protocol::Tcp, PortSpec::Single(22)));
    }
}

#[test]
fn duplicates_are_refused() {
    let a = rule("A", Protocol::Tcp, PortSpec::Single(22));
    let same = rule("B", Protocol::Tcp, PortSpec::Single(22));
    let other_proto = rule("C", Protocol::Udp, PortSpec::Single(22));
    let reordered = rule("D", Protocol::Tcp, PortSpec::Multiple(vec![80, 22]));
    assert!(validate_against(&same, std::slice::from_ref(&a)).is_err());
    assert!(validate_against(&other_proto, std::slice::from_ref(&a)).is_ok());
    let m2 = rule("E", Protocol::Tcp, PortSpec::Multiple(vec![22, 80]));
    assert!(
        validate_against(&m2, std::slice::from_ref(&reordered)).is_err(),
        "même ensemble de ports"
    );
}

#[test]
fn catalog_matches_legacy_presets() {
    let root = std::env::var_os("GLFOS_CC_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/corpus"));
    let text = std::fs::read_to_string(root.join("expected/legacy/nix-firewall-mngt/presets.json"))
        .unwrap();
    let legacy: Value = serde_json::from_str(&text).unwrap();
    let mut legacy_rules = vec![];
    for c in legacy["categories"].as_array().unwrap() {
        for r in c["rules"].as_array().unwrap() {
            legacy_rules.push(r.clone());
        }
    }
    let ours: Vec<_> = catalog().all().collect();
    assert_eq!(ours.len(), legacy_rules.len(), "nombre de presets");
    for lr in &legacy_rules {
        let name = lr["name"].as_str().unwrap();
        let p = ours
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("preset {name:?} manquant"));
        let want = match lr["protocol"].as_str().unwrap() {
            "tcp" => Protocol::Tcp,
            "udp" => Protocol::Udp,
            _ => Protocol::Both,
        };
        assert_eq!(p.protocol, want, "{name}");
        let ports = &lr["ports"];
        let want_ports = if let Some(s) = ports["single"].as_u64() {
            PortSpec::Single(s as u16)
        } else if let Some(l) = ports["multiple"].as_array() {
            PortSpec::Multiple(l.iter().map(|x| x.as_u64().unwrap() as u16).collect())
        } else {
            PortSpec::Range(
                ports["range"][0].as_u64().unwrap() as u16,
                ports["range"][1].as_u64().unwrap() as u16,
            )
        };
        assert_eq!(p.ports, want_ports, "{name}");
    }
}

#[test]
fn every_preset_is_recognized_alone_and_valid() {
    for p in catalog().all() {
        let r = p.to_rule();
        assert!(validate_rule(&r).is_ok(), "{}", p.name);
        let got = recognize(std::slice::from_ref(&r));
        assert!(got.contains(&p.id), "preset {} non reconnu : {got:?}", p.id);
    }
    assert!(recognize(&[]).is_empty());
}

#[test]
fn preset_ids_are_unique() {
    let ids: Vec<_> = catalog().all().map(|p| p.id.clone()).collect();
    let set: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!(ids.len(), set.len());
}
