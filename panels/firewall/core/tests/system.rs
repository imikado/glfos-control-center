//! Le panneau Pare-feu chargé sur une arborescence simulée : migration v0 des
//! `# nfm:` sur tout le corpus, génération pour les scénarios de TEST-00,
//! fichiers modifiés à la main, propriétés.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use std::collections::BTreeSet;

use glfos_panel_api::{Availability, FileOp, PanelBackend, PanelError};
use glfos_panel_firewall::nix::reader::parse;
use glfos_panel_firewall::shared::{PortSpec, Protocol, Rule};
use glfos_panel_firewall::{backend, Backend};
use glfos_panel_testkit::proptest::prelude::*;
use glfos_panel_testkit::{apply_ops, corpus, NixosTree, TestPorts};
use serde_json::Value;

const NIX: &str = "customConfig/GLF-Apps/firewall/firewall.nix";
const JSON: &str = "customConfig/GLF-Apps/firewall/settings.json";
const LEGACY: &str = "customConfig/firewall.nix";

const CORPUS: [&str; 11] = [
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

fn load(tree: &NixosTree) -> Backend {
    let t = TestPorts::with_tree(tree);
    let mut b = backend(&t.ports());
    let data = b.load_job()().expect("lecture");
    b.on_loaded(data).unwrap();
    b
}

fn legacy_tree(name: &str) -> NixosTree {
    NixosTree::fresh_install()
        .with_corpus_file(LEGACY, &format!("firewall/{name}.nix"))
        .unwrap()
}

fn open_ports(nix: &str) -> BTreeSet<(bool, u16)> {
    let e = parse(nix).unwrap().effective;
    let mut s = BTreeSet::new();
    for p in &e.tcp {
        s.insert((false, *p));
    }
    for p in &e.udp {
        s.insert((true, *p));
    }
    for (a, b) in &e.tcp_ranges {
        (*a..=*b).for_each(|p| {
            s.insert((false, p));
        });
    }
    for (a, b) in &e.udp_ranges {
        (*a..=*b).for_each(|p| {
            s.insert((true, p));
        });
    }
    s
}

fn migrate(tree: &mut NixosTree) -> Backend {
    let b = load(tree);
    let migs = b.migrations();
    assert_eq!(migs.len(), 1, "migration v0 non détectée");
    assert_eq!(migs[0].id(), "firewall-v0-nfm");
    let mut ops = migs[0].operations(&[]).unwrap();
    ops.extend(b.contribution().unwrap().files);
    apply_ops(tree, &ops).unwrap();
    load(tree)
}

#[test]
fn v0_migration_on_whole_corpus_loses_no_port() {
    if !corpus::available() {
        eprintln!("corpus absent : test sauté");
        return;
    }
    for name in CORPUS {
        let mut tree = legacy_tree(name);
        let before = tree.get_str(LEGACY).unwrap();
        let b = load(&tree);
        if b.migrations().is_empty() {
            // Écart voulu : fichier avec attribut étranger, non migré, panneau Degraded.
            assert!(
                matches!(b.availability(), Availability::Degraded(_)),
                "{name}"
            );
            assert_eq!(
                tree.get_str(LEGACY).unwrap(),
                before,
                "{name}: fichier touché"
            );
            continue;
        }
        let after = migrate(&mut tree);
        assert!(tree.get(LEGACY).is_none(), "{name}: ancien fichier resté");
        assert!(
            matches!(after.availability(), Availability::Available),
            "{name}"
        );
        let new_nix = tree
            .get_str(NIX)
            .unwrap_or_else(|| panic!("{name}: {NIX} absent"));
        assert!(tree.get(JSON).is_some(), "{name}");
        assert_eq!(
            open_ports(&new_nix),
            open_ports(&before),
            "{name}: ports perdus"
        );
        // Idempotence : plus de migration, plus rien à écrire.
        assert!(after.migrations().is_empty(), "{name}");
        assert!(
            after.contribution().unwrap().files.is_empty(),
            "{name}: réécriture inutile"
        );
    }
}

#[test]
fn v0_migration_keeps_nfm_names() {
    let mut tree = legacy_tree("nfm-names-custom");
    let names: Vec<String> =
        glfos_panel_firewall::nix::reader::parse_names(&tree.get_str(LEGACY).unwrap())
            .into_iter()
            .map(|n| n.name)
            .collect();
    assert!(!names.is_empty());
    let after = migrate(&mut tree);
    let kept: Vec<String> = after
        .features()
        .rules
        .items()
        .iter()
        .map(|r| r.name.clone())
        .collect();
    for n in names {
        assert!(kept.contains(&n), "nom {n:?} perdu : {kept:?}");
    }
}

#[test]
fn fresh_install_has_nothing_to_migrate_or_write() {
    let b = load(&NixosTree::fresh_install());
    assert!(b.migrations().is_empty());
    assert!(matches!(b.availability(), Availability::Available));
}

fn spec_of(v: &Value) -> PortSpec {
    let s = v.as_str().unwrap();
    PortSpec::parse_key(s).unwrap()
}

#[test]
fn legacy_generate_scenarios_open_the_same_ports() {
    if !corpus::available() {
        return;
    }
    for name in [
        "all-presets",
        "both-multiple-ports",
        "custom-mixed",
        "disabled-firewall",
        "empty-enabled",
        "overlapping-rules",
        "preset-subset-renamed",
        "special-characters",
    ] {
        let sc: Value = serde_json::from_str(
            &corpus::read(&format!("scenarios/firewall/{name}.json")).unwrap(),
        )
        .unwrap();
        let leg: Value = serde_json::from_str(
            &corpus::read(&format!(
                "expected/legacy/nix-firewall-mngt/generate/{name}.json"
            ))
            .unwrap(),
        )
        .unwrap();
        let mut b = load(&NixosTree::fresh_install());
        b.features_mut()
            .rules
            .set_enabled(sc["enabled"].as_bool().unwrap());
        if sc["use_all_presets"].as_bool().unwrap_or(false) {
            let ids: Vec<String> = glfos_panel_firewall::presets::domain::catalog()
                .all()
                .map(|p| p.id.clone())
                .collect();
            b.add_presets(&ids);
        }
        for r in sc["rules"].as_array().unwrap() {
            let proto = match r["protocol"].as_str().unwrap() {
                "tcp" => Protocol::Tcp,
                "udp" => Protocol::Udp,
                _ => Protocol::Both,
            };
            let added = b.features_mut().rules.add(Rule::new(
                r["name"].as_str().unwrap(),
                proto,
                spec_of(&r["ports"]),
            ));
            if let (Ok(i), Some(false)) = (added, r["enabled"].as_bool()) {
                b.features_mut().rules.set_rule_enabled(i, false);
            }
        }
        for i in sc["trusted_interfaces"].as_array().unwrap() {
            let _ = b.features_mut().interfaces.add(i.as_str().unwrap());
        }
        let files = b.contribution().unwrap().files;
        let nix = files.iter().find_map(|op| match op {
            FileOp::Write { path, content, .. } if path.as_str().ends_with("firewall.nix") => {
                Some(content.clone())
            }
            _ => None,
        });
        let Some(nix) = nix else {
            // Rien à écrire : ne se produit que pour un état identique à une installation fraîche.
            assert!(
                sc["rules"].as_array().unwrap().is_empty()
                    && !sc["use_all_presets"].as_bool().unwrap_or(false),
                "{name}: aucune écriture"
            );
            continue;
        };
        let ports = open_ports(&nix);
        let mut want: BTreeSet<(bool, u16)> = BTreeSet::new();
        for r in leg["config"]["rules"].as_array().unwrap() {
            if !r["enabled"].as_bool().unwrap() {
                continue;
            }
            let pp = &r["ports"];
            let list: Vec<u64> = if let Some(s) = pp["single"].as_u64() {
                vec![s]
            } else if let Some(l) = pp["multiple"].as_array() {
                l.iter().map(|x| x.as_u64().unwrap()).collect()
            } else {
                (pp["range"][0].as_u64().unwrap()..=pp["range"][1].as_u64().unwrap()).collect()
            };
            let proto = r["protocol"].as_str().unwrap();
            for p in list {
                if proto != "udp" {
                    want.insert((false, p as u16));
                }
                if proto != "tcp" {
                    want.insert((true, p as u16));
                }
            }
        }
        assert_eq!(ports, want, "{name}");
        // Le fichier généré est du Nix valide et déterministe.
        assert_eq!(
            nix,
            b.contribution()
                .unwrap()
                .files
                .iter()
                .find_map(|op| match op {
                    FileOp::Write { path, content, .. }
                        if path.as_str().ends_with("firewall.nix") =>
                        Some(content.clone()),
                    _ => None,
                })
                .unwrap(),
            "{name}: non déterministe"
        );
        glfos_panel_testkit::assert_nix_snapshot!(name, nix);
    }
}

#[test]
fn hand_edited_unrecognized_nix_is_degraded_never_empty() {
    let mut tree = NixosTree::fresh_install();
    let mut b = load(&tree);
    let _ = b
        .features_mut()
        .rules
        .add(Rule::new("SSH", Protocol::Tcp, PortSpec::Single(22)));
    apply_ops(&mut tree, &b.contribution().unwrap().files).unwrap();
    // Valeur calculée : non reconnue.
    let broken = tree
        .get_str(NIX)
        .unwrap()
        .replace("allowedTCPPorts = [", "allowedTCPPorts = lib.mkForce [");
    let tree = tree.with_file(NIX, &broken);
    let b = load(&tree);
    assert!(matches!(b.availability(), Availability::Degraded(_)));
    assert!(matches!(b.contribution(), Err(PanelError::Degraded(_))));
}

#[test]
fn hand_added_port_is_taken_over() {
    let mut tree = NixosTree::fresh_install();
    let mut b = load(&tree);
    let _ = b
        .features_mut()
        .rules
        .add(Rule::new("SSH", Protocol::Tcp, PortSpec::Single(22)));
    apply_ops(&mut tree, &b.contribution().unwrap().files).unwrap();
    let edited = tree
        .get_str(NIX)
        .unwrap()
        .replace("allowedTCPPorts = [ 22", "allowedTCPPorts = [ 22 9999");
    let tree = tree.with_file(NIX, &edited);
    let b = load(&tree);
    assert!(matches!(
        b.availability(),
        Availability::Available | Availability::Degraded(_)
    ));
    if matches!(b.availability(), Availability::Available) {
        let ports: Vec<_> = b
            .features()
            .rules
            .items()
            .iter()
            .map(|r| r.ports.key())
            .collect();
        assert!(ports.iter().any(|p| p == "9999"), "{ports:?}");
    }
}

#[test]
fn disabled_rule_is_kept_in_settings_but_not_opened() {
    let mut b = load(&NixosTree::fresh_install());
    let _ = b
        .features_mut()
        .rules
        .add(Rule::new("SSH", Protocol::Tcp, PortSpec::Single(22)));
    let _ = b
        .features_mut()
        .rules
        .add(Rule::new("Web", Protocol::Tcp, PortSpec::Single(80)));
    b.features_mut().rules.set_rule_enabled(1, false);
    let files = b.contribution().unwrap().files;
    let mut tree = NixosTree::fresh_install();
    apply_ops(&mut tree, &files).unwrap();
    assert_eq!(
        open_ports(&tree.get_str(NIX).unwrap()),
        BTreeSet::from([(false, 22)])
    );
    let again = load(&tree);
    assert_eq!(again.features().rules.items().len(), 2);
    assert!(!again.features().rules.items()[1].enabled);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Un nom quelconque ne produit jamais de Nix invalide, et le nom revient intact.
    #[test]
    fn arbitrary_names_never_break_the_nix(name in glfos_panel_testkit::strategies::nix_hostile_string(), port in 1u16..=65535) {
        let mut b = load(&NixosTree::fresh_install());
        if b.features_mut().rules.add(Rule::new(name.clone(), Protocol::Both, PortSpec::Single(port))).is_ok() {
            let files = b.contribution().unwrap().files;
            let mut tree = NixosTree::fresh_install();
            apply_ops(&mut tree, &files).unwrap();
            let nix = tree.get_str(NIX).unwrap();
            prop_assert!(glfos_nix::validate::validate(&nix, &glfos_panel_testkit::doubles::ScriptedNix::new()).is_ok(), "{nix}");
            let again = load(&tree);
            prop_assert_eq!(&again.features().rules.items()[0].name, &name);
        }
    }

    /// Aller-retour : ce qui est écrit puis relu est identique, pour des règles quelconques.
    #[test]
    fn round_trip_arbitrary_rules(ports in glfos_panel_testkit::proptest::collection::vec(1u16..=65535, 1..6), udp in any::<bool>(), range in any::<bool>()) {
        let mut b = load(&NixosTree::fresh_install());
        let spec = if range {
            let (lo, hi) = (*ports.iter().min().unwrap(), *ports.iter().max().unwrap());
            if lo == hi { PortSpec::Single(lo) } else { PortSpec::Range(lo, hi) }
        } else {
            PortSpec::from_list(&ports).unwrap()
        };
        let proto = if udp { Protocol::Both } else { Protocol::Tcp };
        prop_assume!(b.features_mut().rules.add(Rule::new("R", proto, spec.clone())).is_ok());
        let mut tree = NixosTree::fresh_install();
        apply_ops(&mut tree, &b.contribution().unwrap().files).unwrap();
        let again = load(&tree);
        prop_assert_eq!(again.features().rules.items().len(), 1);
        prop_assert!(again.contribution().unwrap().files.is_empty());
    }
}
