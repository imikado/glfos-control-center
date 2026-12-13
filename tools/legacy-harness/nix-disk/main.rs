// Harnais de caractérisation de nix-disk.
//
// Ce fichier est recopié en `src/main.rs` d'une crate jetable, à côté des
// modules `models` et `utils` recopiés tels quels depuis l'ancienne
// application (aucune modification). Il exécute le code d'origine sur le
// corpus et enregistre les résultats en JSON.
//
// Fonctions caractérisées (toutes publiques) :
// - `parse_nix_filesystems` : lecture des blocs fileSystems ;
// - `get_nix_disks_config` : réécriture de hardware-configuration.nix
//   (blocs critiques préservés, options par système de fichiers) ;
// - `find_missing_partitions` : partitions configurées mais absentes.
// `get_disks` n'est pas caractérisée : elle lit /proc/partitions et appelle
// lsblk et blkid sur la vraie machine (limite documentée dans le README).
//
// Usage : legacy-harness-nix-disk <dossier tests/corpus> <dossier de sortie>

#![allow(dead_code)]

mod models;
mod utils;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use models::{Disk, Partition};
use serde_json::{json, Value};

fn partition_json(p: &Partition) -> Value {
    json!({
        "path": p.path.to_string_lossy(),
        "uuid_path": p.uuid_path.to_string_lossy(),
        "mount_points": p.mount_points,
        "fs_type": p.fs_type,
        "size": p.size,
        "label": p.label,
    })
}

/// Le résultat de `parse_nix_filesystems` est une HashMap : triée par chemin
/// pour une sortie stable.
fn parsed_json(content: &str) -> Value {
    match utils::parse_nix_filesystems(content) {
        Ok(map) => {
            let sorted: BTreeMap<String, Value> = map
                .iter()
                .map(|(k, v)| (k.to_string_lossy().to_string(), partition_json(v)))
                .collect();
            json!({ "ok": true, "partitions": sorted })
        }
        Err(e) => json!({ "ok": false, "error": format!("{e:#}") }),
    }
}

fn partition_from(v: &Value) -> Partition {
    Partition::new(
        PathBuf::from(v["path"].as_str().unwrap()),
        PathBuf::from(v["uuid_path"].as_str().unwrap()),
        v["mount_points"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| m.as_str().unwrap().to_string())
            .collect(),
        v["fs_type"].as_str().map(str::to_string),
        v["size"].as_u64().unwrap_or(0),
        v["label"].as_str().map(str::to_string),
    )
}

fn disks_from(v: &Value) -> Vec<Disk> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|d| {
            Disk::new(
                PathBuf::from(d["path"].as_str().unwrap()),
                d["partitions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(partition_from)
                    .collect(),
                d["size"].as_u64().unwrap_or(0),
            )
        })
        .collect()
}

fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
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

/// Lecture de chaque hardware-configuration.nix, et réécriture avec une
/// liste de disques vide : montre ce que nix-disk garde (points critiques)
/// et ce qu'il retire.
fn characterize_parse(corpus: &Path, out: &Path) {
    for file in files(&corpus.join("hardware-configuration"), "nix") {
        let content = fs::read_to_string(&file).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().to_string();
        let rewritten = utils::get_nix_disks_config(&content, &[]);
        let rewritten = match rewritten {
            Ok(text) => json!({ "ok": true, "output_parses": nix_parses(&text), "reparsed": parsed_json(&text), "output": text }),
            Err(e) => json!({ "ok": false, "error": format!("{e:#}") }),
        };
        write_json(
            &out.join("parse").join(format!("{stem}.json")),
            &json!({
                "input": rel(corpus, &file),
                "parse_nix_filesystems": parsed_json(&content),
                "rewrite_with_no_disks": rewritten,
            }),
        );
    }
}

/// Scénarios : un hardware-configuration.nix du corpus et une liste de
/// disques telle que l'interface la construit ; sortie de
/// get_nix_disks_config, relecture, partitions manquantes.
fn characterize_scenarios(corpus: &Path, out: &Path) {
    for file in files(&corpus.join("scenarios/disk"), "json") {
        let scenario: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().to_string();
        let hw_path = corpus.join(scenario["hardware_configuration"].as_str().unwrap());
        let content = fs::read_to_string(&hw_path).unwrap();
        let disks = disks_from(&scenario["disks"]);
        let written = match utils::get_nix_disks_config(&content, &disks) {
            Ok(text) => json!({ "ok": true, "output_parses": nix_parses(&text), "reparsed": parsed_json(&text), "output": text }),
            Err(e) => json!({ "ok": false, "error": format!("{e:#}") }),
        };
        // Partitions configurées (lues dans le fichier) absentes des disques
        // présents (liste `present_disks`, ou `disks` à défaut).
        let configured: Vec<Partition> = utils::parse_nix_filesystems(&content)
            .map(|m| {
                let mut v: Vec<Partition> = m.into_values().collect();
                v.sort_by(|a, b| a.path.cmp(&b.path));
                v
            })
            .unwrap_or_default();
        let present = if scenario["present_disks"].is_null() {
            disks.clone()
        } else {
            disks_from(&scenario["present_disks"])
        };
        let missing = utils::find_missing_partitions(&configured, &present);
        write_json(
            &out.join("write").join(format!("{stem}.json")),
            &json!({
                "scenario": rel(corpus, &file),
                "hardware_configuration": rel(corpus, &hw_path),
                "get_nix_disks_config": written,
                "find_missing_partitions": missing.iter().map(partition_json).collect::<Vec<_>>(),
            }),
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let corpus = PathBuf::from(&args[1]);
    let out = PathBuf::from(&args[2]);
    characterize_parse(&corpus, &out);
    characterize_scenarios(&corpus, &out);
}
