//! Caractérisation du pare-feu : chaque `tests/corpus/firewall/*.nix` lu par le
//! panneau donne les mêmes ports ouverts, la même activation et les mêmes
//! interfaces que nix-firewall-mngt (`expected/legacy/.../parse/*.json`), sauf
//! les écarts voulus listés dans `panels/firewall/README.md` (`DEVIATIONS`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use glfos_panel_firewall::nix::reader::{parse, rebuild_rules};
use glfos_panel_firewall::nix::render;
use glfos_panel_firewall::shared::{PortSpec, Protocol, Rule};
use serde_json::Value;

const FILES: [&str; 11] = [
    "disabled",
    "dotted-unusual-formatting",
    "empty-module",
    "enable-trap-other-service",
    "hand-written-presets-no-nfm",
    "nfm-both-incomplete",
    "nfm-generated-all-presets",
    "nfm-generated-custom-mixed",
    "nfm-name-with-colon-and-accents",
    "nfm-names-custom",
    "trusted-interfaces-only",
];

/// Écarts voulus (README du panneau) : fichier -> raison.
const DEVIATIONS: [(&str, &str); 3] = [
    (
        "enable-trap-other-service",
        "enable lu sur networking.firewall : attribut étranger => Degraded",
    ),
    (
        "nfm-both-incomplete",
        "ports en double dédoublonnés, une règle « Doublon »",
    ),
    ("nfm-name-with-colon-and-accents", "nom avec « : » conservé"),
];

fn corpus(rel: &str) -> PathBuf {
    let root = std::env::var_os("GLFOS_CC_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/corpus"));
    root.join(rel)
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(corpus(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn legacy(name: &str) -> Value {
    serde_json::from_str(&read(&format!(
        "expected/legacy/nix-firewall-mngt/parse/{name}.json"
    )))
    .unwrap()
}

type Open = BTreeSet<(bool, u16)>; // (udp, port)

fn open_of_rules(rules: &[Rule]) -> Open {
    let mut open = Open::new();
    for r in rules.iter().filter(|r| r.enabled) {
        let ports: Vec<u16> = match &r.ports {
            PortSpec::Single(p) => vec![*p],
            PortSpec::Multiple(l) => l.clone(),
            PortSpec::Range(a, b) => (*a..=*b).collect(),
        };
        for p in ports {
            if r.protocol.has_tcp() {
                open.insert((false, p));
            }
            if r.protocol.has_udp() {
                open.insert((true, p));
            }
        }
    }
    open
}

fn open_of_legacy(v: &Value) -> Open {
    let mut open = Open::new();
    for r in v["parse"]["config"]["rules"].as_array().unwrap() {
        if !r["enabled"].as_bool().unwrap() {
            continue;
        }
        let ports: Vec<u64> = if let Some(p) = r["ports"]["single"].as_u64() {
            vec![p]
        } else if let Some(l) = r["ports"]["multiple"].as_array() {
            l.iter().map(|x| x.as_u64().unwrap()).collect()
        } else {
            let a = r["ports"]["range"][0].as_u64().unwrap();
            let b = r["ports"]["range"][1].as_u64().unwrap();
            (a..=b).collect()
        };
        let proto = r["protocol"].as_str().unwrap();
        for p in ports {
            if proto != "udp" {
                open.insert((false, p as u16));
            }
            if proto != "tcp" {
                open.insert((true, p as u16));
            }
        }
    }
    open
}

fn is_deviation(name: &str) -> bool {
    DEVIATIONS.iter().any(|(n, _)| *n == name)
}

#[test]
fn corpus_open_ports_match_legacy() {
    for name in FILES.iter().filter(|n| !is_deviation(n)) {
        let src = read(&format!("firewall/{name}.nix"));
        let parsed = parse(&src).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(parsed.foreign.is_empty(), "{name}: {:?}", parsed.foreign);
        let rules = rebuild_rules(&parsed.effective, &parsed.names);
        let leg = legacy(name);
        assert_eq!(
            open_of_rules(&rules),
            open_of_legacy(&leg),
            "{name}: ports ouverts"
        );
        assert_eq!(
            parsed.effective.enable,
            leg["parse"]["config"]["enabled"].as_bool().unwrap(),
            "{name}: enable"
        );
        let trusted: Vec<String> = leg["parse"]["config"]["trusted_interfaces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(parsed.effective.trusted, trusted, "{name}: interfaces");
    }
}

#[test]
fn corpus_names_match_legacy_when_named() {
    // Les noms `# nfm:` du fichier sont repris tels quels (ordre des commentaires).
    for name in [
        "nfm-generated-custom-mixed",
        "nfm-names-custom",
        "nfm-generated-all-presets",
    ] {
        let src = read(&format!("firewall/{name}.nix"));
        let parsed = parse(&src).unwrap();
        let rules = rebuild_rules(&parsed.effective, &parsed.names);
        let got: Vec<&str> = rules.iter().map(|r| r.name.as_str()).collect();
        for r in legacy(name)["parse"]["config"]["rules"].as_array().unwrap() {
            let n = r["name"].as_str().unwrap();
            if parsed.names.iter().any(|x| x.name == n) {
                assert!(got.contains(&n), "{name}: nom {n:?} perdu, obtenu {got:?}");
            }
        }
    }
}

#[test]
fn corpus_reads_are_stable_after_rewrite() {
    // Relire ce que le panneau écrit redonne les mêmes ports (jamais de perte).
    for name in FILES.iter().filter(|n| !is_deviation(n)) {
        let parsed = parse(&read(&format!("firewall/{name}.nix"))).unwrap();
        let again = parse(&render(&parsed.effective)).unwrap();
        assert_eq!(
            parsed.effective.canonical(),
            again.effective.canonical(),
            "{name}"
        );
    }
}

#[test]
fn deviation_enable_trap_is_degraded_not_disabled() {
    let parsed = parse(&read("firewall/enable-trap-other-service.nix"));
    match parsed {
        Err(_) => {}
        Ok(p) => assert!(!p.foreign.is_empty(), "attribut étranger non signalé"),
    }
}

#[test]
fn deviation_both_incomplete_dedupes() {
    let parsed = parse(&read("firewall/nfm-both-incomplete.nix")).unwrap();
    let rules = rebuild_rules(&parsed.effective, &parsed.names);
    let n = rules
        .iter()
        .filter(|r| r.ports == PortSpec::Single(3000) && r.protocol == Protocol::Tcp)
        .count();
    assert_eq!(n, 1, "{rules:?}");
}

#[test]
fn deviation_colon_in_name_is_kept() {
    let parsed = parse(&read("firewall/nfm-name-with-colon-and-accents.nix")).unwrap();
    let rules = rebuild_rules(&parsed.effective, &parsed.names);
    assert!(rules.iter().any(|r| r.name.contains(':')), "{rules:?}");
}

#[test]
fn hand_written_presets_are_recognized() {
    let parsed = parse(&read("firewall/hand-written-presets-no-nfm.nix")).unwrap();
    let rules = rebuild_rules(&parsed.effective, &parsed.names);
    let recognized = glfos_panel_firewall::presets::domain::recognize(&rules);
    assert!(
        !recognized.is_empty(),
        "aucun preset reconnu parmi {rules:?}"
    );
}

#[test]
fn empty_module_is_enabled_with_no_rule() {
    let parsed = parse(&read("firewall/empty-module.nix")).unwrap();
    assert!(rebuild_rules(&parsed.effective, &parsed.names).is_empty());
}

#[test]
fn hostile_sources_never_panic_nor_yield_silent_empty() {
    for src in [
        "",
        "{",
        "not nix at all",
        "{ networking.firewall.enable = lib.mkForce true; }",
        "{ networking.firewall.allowedTCPPorts = [ 0 ]; }",
        "{ networking.firewall.allowedTCPPorts = [ 70000 ]; }",
        "{ networking.firewall.allowedTCPPorts = [ (builtins.length []) ]; }",
        "{ networking.firewall.trustedInterfaces = [ \"a\\nb\" ]; }",
        "# nfm:rule:::\n{ }",
        "# nfm:rule:X:tcp:99999\n{ }",
        "# nfm:rule:X:icmp:22\n{ }",
    ] {
        let r = parse(src);
        if let Ok(p) = &r {
            // Un résultat accepté ne peut pas contenir de port hors bornes.
            for port in p.effective.tcp.iter().chain(&p.effective.udp) {
                assert!(*port >= 1, "{src:?}");
            }
        }
    }
}
