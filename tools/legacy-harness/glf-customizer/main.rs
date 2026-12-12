// Harnais de caractérisation de glf-customizer.
//
// Ce fichier est recopié en `src/main.rs` d'une crate jetable, à côté des
// modules `domain`, `infrastructure` et `application` recopiés tels quels
// depuis glf-customizer (sans l'interface GTK). Il caractérise :
// - la lecture de customized.nix (`state::parse_state`, avec et sans le
//   catalogue du mode avancé), `region_hostname`, `has_foreign_imports` ;
// - la lecture et la réécriture de l'état durable
//   (`parse_versioned_state`, `render_versioned_state`) ;
// - la réécriture de customized.nix et de l'état à partir d'un état donné :
//   le chemin `--apply --dry-run` de l'application (`apply::run_apply`), avec
//   les chemins surchargés par les variables GLF_CUSTOMIZER_*, exécuté dans
//   un sous-processus (ce binaire relancé avec `--inner-apply`).
//
// Usage : legacy-harness-glf-customizer <dossier tests/corpus> <dossier de sortie>

#![allow(dead_code, unused_imports)]

mod application;
mod domain;
mod infrastructure;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use domain::accounts::{Accounts, ManagedAccount};
use domain::advanced::AdvancedCatalog;
use infrastructure::state::{self, State};
use infrastructure::{catalog_reader, nix_writer};
use serde_json::{json, Value};

fn account_json(a: &ManagedAccount) -> Value {
    json!({ "description": a.description, "admin": a.admin, "groups": a.groups })
}

fn accounts_json(a: &Accounts) -> Value {
    let map = |m: &BTreeMap<String, ManagedAccount>| -> BTreeMap<String, Value> {
        m.iter().map(|(k, v)| (k.clone(), account_json(v))).collect()
    };
    json!({
        "managed": map(&a.managed),
        "untracked": map(&a.untracked),
        "extra_groups": a.extra_groups,
    })
}

fn state_json(s: &State) -> Value {
    json!({
        "profile": s.profile,
        "desktop": s.desktop,
        "overrides": s.overrides,
        "advanced": { "mode": s.advanced.mode, "values": s.advanced.values },
        "advanced_block": s.advanced_block,
        "accounts": accounts_json(&s.accounts),
    })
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

fn load_advanced(path: &Path) -> AdvancedCatalog {
    catalog_reader::read_advanced_from(&path.to_string_lossy())
        .expect("advanced.json illisible")
        .expect("advanced.json absent")
        .0
}

fn characterize_customized(corpus: &Path, out: &Path) {
    let advanced = load_advanced(&corpus.join("customizer-catalog/advanced.json"));
    for file in files(&corpus.join("customized"), "nix") {
        let content = fs::read_to_string(&file).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().to_string();
        write_json(
            &out.join("parse-customized").join(format!("{stem}.json")),
            &json!({
                "input": rel(corpus, &file),
                "parse_state_without_advanced_catalog": state_json(&state::parse_state(&content, None)),
                "parse_state_with_advanced_catalog": state_json(&state::parse_state(&content, Some(&advanced))),
                "region_hostname": state::region_hostname(&content),
                "has_foreign_imports": nix_writer::has_foreign_imports(&content),
            }),
        );
    }
}

fn characterize_state(corpus: &Path, out: &Path) {
    for file in files(&corpus.join("customizer-state"), "nix") {
        let content = fs::read_to_string(&file).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().to_string();
        let value = match state::parse_versioned_state(&content) {
            Ok(s) => {
                let rendered = state::render_versioned_state(&s);
                json!({
                    "ok": true,
                    "state": state_json(&s),
                    "rendered": rendered,
                    "rendered_is_identical": rendered == content,
                })
            }
            Err(e) => json!({ "ok": false, "error": e }),
        };
        write_json(
            &out.join("parse-state").join(format!("{stem}.json")),
            &json!({ "input": rel(corpus, &file), "parse_versioned_state": value }),
        );
    }
}

/// Scénario : fichiers existants + arguments de `--apply` ; on relance ce
/// binaire avec `--inner-apply` dans un dossier temporaire isolé.
fn characterize_apply(corpus: &Path, out: &Path, scratch: &Path) {
    let me = std::env::current_exe().unwrap();
    for file in files(&corpus.join("scenarios/customizer"), "json") {
        let scenario: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().to_string();
        let dir = scratch.join(&stem);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sys/sw/bin")).unwrap();
        fs::create_dir_all(dir.join("etc")).unwrap();
        let copy = |key: &str, name: &str| {
            if let Some(src) = scenario[key].as_str() {
                fs::copy(corpus.join(src), dir.join(name)).unwrap();
            }
        };
        copy("customized", "customized.nix");
        copy("state", "glf-customizer-state.nix");
        copy("configuration", "configuration.nix");
        copy("flake", "flake.nix");
        let catalog = corpus.join(scenario["catalog"].as_str().unwrap_or("customizer-catalog/catalog.json"));
        let advanced = scenario["advanced"]
            .as_str()
            .map(|a| corpus.join(a))
            .unwrap_or_else(|| dir.join("absent.json"));
        let args: Vec<String> = scenario["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_string())
            .collect();
        let output = Command::new(&me)
            .arg("--inner-apply")
            .args(["--apply", "--dry-run"])
            .args(&args)
            .env_clear()
            .env("LANG", "C")
            .env("GLF_CUSTOMIZER_CATALOG", &catalog)
            .env("GLF_CUSTOMIZER_ADVANCED", &advanced)
            .env("GLF_CUSTOMIZER_FILE", dir.join("customized.nix"))
            .env("GLF_CUSTOMIZER_FLAKE", &dir)
            .env("GLF_CUSTOMIZER_SYSTEM", dir.join("sys"))
            .env("GLF_CUSTOMIZER_ETC", dir.join("etc"))
            .env("GLF_CUSTOMIZER_DECLARED_USERS", dir.join("declared-users"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        // Sortie du dry-run : "# (dry-run) <customized>\n<contenu># (dry-run) <état>\n<contenu>".
        let mut parts = stdout.split("# (dry-run) ").skip(1).map(|p| {
            let (_, body) = p.split_once('\n').unwrap_or((p, ""));
            body.to_string()
        });
        let customized = parts.next();
        let durable = parts.next();
        let customized_parses = customized.as_deref().map(nix_parses);
        // Les chemins du dossier temporaire sont remplacés pour une sortie stable.
        let scrub = |s: &str| s.replace(&dir.to_string_lossy().to_string(), "<dossier>");
        write_json(
            &out.join("apply-dry-run").join(format!("{stem}.json")),
            &json!({
                "scenario": rel(corpus, &file),
                "args": args,
                "exit_code": output.status.code(),
                "customized_nix": customized,
                "customized_nix_parses": customized_parses,
                "state_nix": durable,
                "stderr": scrub(&stderr),
            }),
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--inner-apply") {
        let rest: Vec<String> = std::iter::once("glf-customizer".to_string())
            .chain(args[2..].iter().cloned())
            .collect();
        std::process::exit(infrastructure::apply::run_apply(&rest));
    }
    let corpus = PathBuf::from(&args[1]);
    let out = PathBuf::from(&args[2]);
    let scratch = std::env::temp_dir().join("legacy-harness-glf-customizer");
    characterize_customized(&corpus, &out);
    characterize_state(&corpus, &out);
    characterize_apply(&corpus, &out, &scratch);
}
