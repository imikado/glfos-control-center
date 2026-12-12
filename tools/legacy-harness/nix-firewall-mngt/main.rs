// Harnais de caractérisation de nix-firewall-mngt.
//
// Ce fichier est recopié en `src/main.rs` d'une crate jetable, à côté des
// modules `models` et `utils` recopiés tels quels depuis l'ancienne
// application (aucune modification). Il exécute le code d'origine sur le
// corpus et enregistre les résultats en JSON.
//
// Usage : legacy-harness-nix-firewall-mngt <dossier tests/corpus> <dossier de sortie>

#![allow(dead_code)]

mod models;
mod utils;

use std::fs;
use std::path::{Path, PathBuf};

use models::presets::{get_interface_presets, get_preset_categories};
use models::{FirewallConfig, FirewallRule, PortSpec, Protocol};
use serde_json::{json, Value};

fn protocol_name(p: Protocol) -> &'static str {
    match p {
        Protocol::Tcp => "tcp",
        Protocol::Udp => "udp",
        Protocol::Both => "both",
    }
}

fn ports_json(p: &PortSpec) -> Value {
    match p {
        PortSpec::Single(port) => json!({ "single": port }),
        PortSpec::Range(from, to) => json!({ "range": [from, to] }),
        PortSpec::Multiple(ports) => json!({ "multiple": ports }),
    }
}

fn rule_json(r: &FirewallRule) -> Value {
    json!({
        "name": r.name,
        "protocol": protocol_name(r.protocol),
        "ports": ports_json(&r.ports),
        "enabled": r.enabled,
        "display_label": r.display_label(),
    })
}

fn config_json(c: &FirewallConfig) -> Value {
    json!({
        "enabled": c.enabled,
        "rules": c.rules.iter().map(rule_json).collect::<Vec<_>>(),
        "trusted_interfaces": c.trusted_interfaces,
    })
}

/// Ports au format des commentaires `# nfm:` : "22", "27015-27030", "80,443".
fn parse_ports(s: &str) -> PortSpec {
    if let Some((a, b)) = s.split_once('-') {
        PortSpec::Range(a.trim().parse().unwrap(), b.trim().parse().unwrap())
    } else if s.contains(',') {
        PortSpec::Multiple(s.split(',').map(|p| p.trim().parse().unwrap()).collect())
    } else {
        PortSpec::Single(s.trim().parse().unwrap())
    }
}

fn parse_protocol(s: &str) -> Protocol {
    match s {
        "tcp" => Protocol::Tcp,
        "udp" => Protocol::Udp,
        "both" => Protocol::Both,
        other => panic!("protocole inconnu dans le scénario : {other}"),
    }
}

/// Construit un FirewallConfig de l'ancienne application depuis un scénario.
fn config_from_scenario(s: &Value) -> FirewallConfig {
    let mut config = FirewallConfig {
        enabled: s["enabled"].as_bool().unwrap_or(true),
        ..FirewallConfig::default()
    };
    if s["use_all_presets"].as_bool().unwrap_or(false) {
        config.rules.extend(models::presets::get_all_presets());
    }
    for r in s["rules"].as_array().into_iter().flatten() {
        let mut rule = FirewallRule::new(
            r["name"].as_str().unwrap(),
            parse_protocol(r["protocol"].as_str().unwrap()),
            parse_ports(r["ports"].as_str().unwrap()),
        );
        rule.enabled = r["enabled"].as_bool().unwrap_or(true);
        config.rules.push(rule);
    }
    for i in s["trusted_interfaces"].as_array().into_iter().flatten() {
        config.trusted_interfaces.push(i.as_str().unwrap().to_string());
    }
    config
}

fn nix_files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|e| e == ext));
    files.sort();
    files
}

/// Le texte est-il du Nix syntaxiquement valide ? (`nix-instantiate --parse`)
fn nix_parses(text: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("nix-instantiate")
        .args(["--parse", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("nix-instantiate introuvable");
    child.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    child.wait().unwrap().success()
}

fn write_json(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut text = serde_json::to_string_pretty(value).unwrap();
    text.push('\n');
    fs::write(path, text).unwrap();
}

fn rel(corpus: &Path, p: &Path) -> String {
    format!(
        "tests/corpus/{}",
        p.strip_prefix(corpus).unwrap().to_string_lossy()
    )
}

/// Lecture d'un firewall.nix, puis ce que l'ancienne application réécrit si
/// l'utilisateur enregistre sans rien changer, puis relecture de ce résultat.
fn characterize_parse(corpus: &Path, out: &Path) {
    for file in nix_files(&corpus.join("firewall"), "nix") {
        let content = fs::read_to_string(&file).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().to_string();
        let value = match utils::parse_firewall_nix(&content) {
            Ok(config) => {
                let rewritten = utils::generate_firewall_nix(&config);
                let reread = utils::parse_firewall_nix(&rewritten).map(|c| config_json(&c));
                let reread = match reread {
                    Ok(v) => v,
                    Err(e) => json!({ "error": e.to_string() }),
                };
                json!({
                    "input": rel(corpus, &file),
                    "parse": { "ok": true, "config": config_json(&config) },
                    "rewritten_unchanged_parses": nix_parses(&rewritten),
                    "rewritten_unchanged": rewritten,
                    "rewritten_reparsed": reread,
                    "rewrite_is_stable": reread == config_json(&config),
                })
            }
            Err(e) => json!({
                "input": rel(corpus, &file),
                "parse": { "ok": false, "error": e.to_string() },
            }),
        };
        write_json(&out.join("parse").join(format!("{stem}.json")), &value);
    }
}

/// Génération d'un firewall.nix pour un jeu de règles donné, et relecture.
fn characterize_generate(corpus: &Path, out: &Path) {
    for file in nix_files(&corpus.join("scenarios/firewall"), "json") {
        let scenario: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().to_string();
        let config = config_from_scenario(&scenario);
        let nix = utils::generate_firewall_nix(&config);
        let reread = match utils::parse_firewall_nix(&nix) {
            Ok(c) => config_json(&c),
            Err(e) => json!({ "error": e.to_string() }),
        };
        let value = json!({
            "scenario": rel(corpus, &file),
            "config": config_json(&config),
            "all_tcp_ports": config.all_tcp_ports(),
            "all_udp_ports": config.all_udp_ports(),
            "generated_nix_parses": nix_parses(&nix),
            "generated_nix": nix,
            "reparsed": reread,
        });
        write_json(&out.join("generate").join(format!("{stem}.json")), &value);
    }
}

/// Insertion de l'import ./firewall.nix dans customConfig/default.nix.
fn characterize_inject(corpus: &Path, out: &Path) {
    for file in nix_files(&corpus.join("customConfig-default"), "nix") {
        let content = fs::read_to_string(&file).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().to_string();
        let result = match utils::inject_firewall_import(&content) {
            Ok(text) => json!({ "ok": true, "output_parses": nix_parses(&text), "unchanged": text == content, "output": text }),
            Err(e) => json!({ "ok": false, "error": e.to_string() }),
        };
        let value = json!({
            "input": rel(corpus, &file),
            "has_firewall_import_before": utils::default_nix_has_firewall_import(&content),
            "inject_firewall_import": result,
        });
        write_json(&out.join("inject-import").join(format!("{stem}.json")), &value);
    }
}

fn characterize_presets(out: &Path) {
    let categories: Vec<Value> = get_preset_categories()
        .iter()
        .map(|c| {
            json!({
                "name": c.name,
                "rules": c.rules.iter().map(rule_json).collect::<Vec<_>>(),
            })
        })
        .collect();
    let interfaces: Vec<Value> = get_interface_presets()
        .iter()
        .map(|(id, label)| json!({ "interface": id, "label": label }))
        .collect();
    write_json(
        &out.join("presets.json"),
        &json!({ "categories": categories, "interface_presets": interfaces }),
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let corpus = PathBuf::from(&args[1]);
    let out = PathBuf::from(&args[2]);
    characterize_parse(&corpus, &out);
    characterize_generate(&corpus, &out);
    characterize_inject(&corpus, &out);
    characterize_presets(&out);
}
