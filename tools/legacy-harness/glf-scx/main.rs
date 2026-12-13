// Harnais de caractérisation de glf-scx.
//
// Ce fichier est recopié en `src/main.rs` d'une crate jetable, à côté de
// `lib.rs` recopié tel quel depuis glf-scx (modèle partagé entre la fenêtre
// et le helper glf-scx-boot : ordonnanceurs, modes, format du fichier de
// démarrage). Il exécute ce code sur le corpus `tests/corpus/scx/`.
//
// Usage : legacy-harness-glf-scx <dossier tests/corpus> <dossier de sortie>

#![allow(dead_code)]

#[path = "lib.rs"]
mod scx;

use std::fs;
use std::path::{Path, PathBuf};

use scx::{BootChoice, Mode};
use serde_json::{json, Value};

fn mode_json(m: Mode) -> Value {
    json!({ "dbus": m as u32, "cli": m.cli_name(), "toml": m.toml_name() })
}

fn choice_json(c: &BootChoice) -> Value {
    json!({ "sched": c.sched, "mode": mode_json(c.mode) })
}

fn write_json(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut text = serde_json::to_string_pretty(value).unwrap();
    text.push('\n');
    fs::write(path, text).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let corpus = PathBuf::from(&args[1]);
    let out = PathBuf::from(&args[2]);

    // Lecture de chaque fichier de démarrage, puis réécriture par to_toml.
    let mut files: Vec<PathBuf> = fs::read_dir(corpus.join("scx"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    files.sort();
    for file in files {
        let content = fs::read_to_string(&file).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().to_string();
        let parsed = BootChoice::parse(&content);
        let value = json!({
            "input": format!("tests/corpus/scx/{}", file.file_name().unwrap().to_string_lossy()),
            "parse": parsed.as_ref().map(choice_json),
            "rewritten": parsed.as_ref().map(BootChoice::to_toml),
        });
        write_json(&out.join("parse").join(format!("{stem}.json")), &value);
    }

    // Format écrit pour chaque ordonnanceur proposé et chaque mode, avec
    // l'aller-retour to_toml -> parse.
    let mut written = Vec::new();
    for sched in scx::SCHEDULERS {
        for mode in Mode::ALL {
            let choice = BootChoice { sched: sched.to_string(), mode };
            let toml = choice.to_toml();
            written.push(json!({
                "sched": sched,
                "mode": mode.toml_name(),
                "toml": toml,
                "round_trip": BootChoice::parse(&toml).as_ref() == Some(&choice),
            }));
        }
    }
    let out_of_range: Vec<Option<Value>> = [5u32, 9u32]
        .iter()
        .map(|n| Mode::from_u32(*n).map(mode_json))
        .collect();
    let modes: Vec<Value> = Mode::ALL.iter().map(|m| mode_json(*m)).collect();
    write_json(
        &out.join("format.json"),
        &json!({
            "boot_file": scx::BOOT_FILE,
            "default_sched": scx::DEFAULT_SCHED,
            "schedulers": scx::SCHEDULERS,
            "modes": modes,
            "mode_from_u32_out_of_range": out_of_range,
            "is_offered": {
                "scx_lavd": scx::is_offered("scx_lavd"),
                "scx_evil": scx::is_offered("scx_evil"),
                "SCX_LAVD": scx::is_offered("SCX_LAVD"),
            },
            "written": written,
        }),
    );
}
