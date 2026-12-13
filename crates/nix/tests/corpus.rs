//! glfos-nix sur le corpus réel anonymisé `tests/corpus/` (spec §4.5, §4.6,
//! §8.2 « Corpus réel ») : insertion de `./GLF-Apps` et retrait des anciens
//! imports sur **tout** `customConfig-default/`, flakes, régions de
//! `customized.nix`, blocs `fileSystems`. Résultats en snapshots `insta`.
//! Tests boîte noire (TEST-02).
//!
//! Le corpus (TEST-00) est fusionné avec l'étiquette `corpus-v1`. Tant qu'il
//! n'est pas dans l'arbre, ces tests le signalent et passent ; dès que le
//! dossier existe, tout fichier attendu manquant les fait échouer.

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use glfos_nix::blocks;
use glfos_nix::flake::{self, Channel, FlakeError};
use glfos_nix::imports::{self, ImportError, LEGACY_IMPORTS};
use glfos_nix::regions::{self, RegionKind};

fn corpus() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    if dir.is_dir() {
        Some(dir)
    } else {
        eprintln!("tests/corpus absent (corpus-v1 pas encore fusionné) : test sauté");
        None
    }
}

/// Fichiers `.nix` d'un dossier du corpus, triés, avec leur nom court.
fn nix_files(dir: &Path) -> Vec<(String, String)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "nix"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "{} is empty", dir.display());
    files
        .into_iter()
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect()
}

fn nix_parse(source: &str) -> Result<(), String> {
    let nix = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("nix-instantiate"))
        .find(|p| p.is_file())
        .expect("nix-instantiate in PATH (nix develop)");
    let mut child = Command::new(nix)
        .args(["--parse", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

/// Le corpus de tests ne contient aucune donnée personnelle (spec §8.2,
/// REQ-TEST-00-001) : `check-anonymized.sh` et son auto-test.
#[test]
fn corpus_is_anonymized() {
    let Some(root) = corpus() else { return };
    let script = root.join("check-anonymized.sh");
    assert!(script.is_file(), "missing {}", script.display());
    for args in [&[][..], &["--self-test"][..]] {
        let out = Command::new("bash")
            .arg(&script)
            .args(args)
            .env("TMPDIR", std::env::temp_dir())
            .output()
            .expect("bash");
        assert!(
            out.status.success(),
            "check-anonymized.sh {args:?} failed:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// Fichiers dont la structure n'est pas modifiable automatiquement (§4.6) :
/// la ligne est à ajouter à la main.
const REFUSED: &[&str] = &["body-mkmerge", "imports-computed"];

/// Lignes que l'insertion peut ajouter (§4.6).
fn is_added_line(line: &str) -> bool {
    let t = line.trim();
    t.is_empty()
        || t == imports::GLF_APPS_COMMENT
        || t == imports::GLF_APPS_IMPORT
        || t == imports::MANUAL_LINE
}

/// Vrai si `kept` est une sous-suite de `lines`.
fn is_subsequence(kept: &[&str], lines: &[&str]) -> bool {
    let mut it = lines.iter();
    kept.iter().all(|k| it.any(|l| l == k))
}

#[test]
fn glf_apps_import_on_the_whole_customconfig_default_corpus() {
    let Some(root) = corpus() else { return };
    let files = nix_files(&root.join("customConfig-default"));
    assert!(files.len() >= 14, "corpus shrank: {}", files.len());
    for (name, src) in files {
        let update = imports::update(&src, &LEGACY_IMPORTS);
        if REFUSED.contains(&name.as_str()) {
            let err = update.expect_err(&name);
            assert!(
                matches!(
                    err,
                    ImportError::ComputedImports { .. } | ImportError::Body(_)
                ),
                "{name}: {err:?}"
            );
            assert!(imports::ensure_glf_apps(&src).is_err(), "{name}");
            insta::assert_snapshot!(format!("import-{name}"), format!("REFUSED: {err}"));
            continue;
        }
        let up = update.unwrap_or_else(|e| panic!("{name}: {e}"));
        let out = &up.content;

        // Analysable par le vrai Nix, ./GLF-Apps présent une seule fois,
        // plus aucun ancien import.
        nix_parse(out).unwrap_or_else(|e| panic!("{name}: {e}\n{out}"));
        let state = imports::inspect(out).unwrap();
        assert!(state.glf_apps, "{name}");
        assert!(state.legacy.is_empty(), "{name}: {:?}", state.legacy);
        assert_eq!(
            out.matches("./GLF-Apps").count(),
            src.matches("./GLF-Apps").count().max(1),
            "{name}"
        );

        // Idempotence : relancée, la mise à jour ne change rien.
        let again = imports::update(out, &LEGACY_IMPORTS).unwrap();
        assert!(!again.changed(), "{name}: not idempotent");
        assert_eq!(&again.content, out);
        assert_eq!(imports::ensure_glf_apps(out).unwrap(), *out, "{name}");

        // Reste du fichier identique : toutes les lignes d'origine qui ne
        // portent pas d'ancien import sont gardées, dans l'ordre et à
        // l'octet près (fins de ligne comprises) ; les seules lignes
        // nouvelles sont celles de l'import.
        let src_lines: Vec<&str> = src.split_inclusive('\n').collect();
        let out_lines: Vec<&str> = out.split_inclusive('\n').collect();
        let kept: Vec<&str> = src_lines
            .iter()
            .copied()
            .filter(|l| !LEGACY_IMPORTS.iter().any(|imp| l.contains(imp)))
            .filter(|l| !(up.added || !up.removed.is_empty()) || !l.contains("imports"))
            // Fin d'une liste `imports` retirée en entier.
            .filter(|l| !(!up.removed.is_empty() && l.trim() == "];"))
            .collect();
        assert!(
            is_subsequence(&kept, &out_lines),
            "{name}: lines lost\n{out}"
        );
        for line in &out_lines {
            if !src_lines.contains(line) {
                assert!(
                    is_added_line(line) || line.contains("imports") || line.trim() == "];",
                    "{name}: unexpected new line {line:?}"
                );
            }
        }
        // Les anciens imports écrits dans une chaîne ou un commentaire ne
        // sont pas des imports : ils restent.
        if name == "unusual-formatting-traps" {
            for line in src_lines.iter().filter(|l| {
                let t = l.trim_start();
                t.starts_with('#') || t.contains('"')
            }) {
                if LEGACY_IMPORTS.iter().any(|imp| line.contains(imp)) {
                    assert!(out_lines.contains(line), "{name}: removed {line:?}");
                }
            }
        }
        // Sans ancien import ni import existant : seules les 3 lignes de §4.6.
        if up.removed.is_empty() && up.added && !src.contains("imports") {
            assert_eq!(out_lines.len(), src_lines.len() + 3, "{name}");
        }
        if name == "already-glf-apps" {
            assert!(!up.added, "{name}");
        }
        insta::assert_snapshot!(
            format!("import-{name}"),
            format!("added: {}\nremoved: {:?}\n---\n{out}", up.added, up.removed)
        );
    }
}

#[test]
fn legacy_imports_are_removed_only_from_the_imports_list() {
    let Some(root) = corpus() else { return };
    for (name, src) in nix_files(&root.join("customConfig-default")) {
        if REFUSED.contains(&name.as_str()) {
            continue;
        }
        let (out, removed) = imports::remove_imports(&src, &LEGACY_IMPORTS).unwrap();
        let before = imports::inspect(&src).unwrap();
        assert_eq!(removed, before.legacy, "{name}");
        nix_parse(&out).unwrap_or_else(|e| panic!("{name}: {e}"));
        // ./GLF-Apps n'est pas ajouté par le seul retrait.
        assert_eq!(
            imports::has_glf_apps(&out).unwrap(),
            before.glf_apps,
            "{name}"
        );
        let (again, none) = imports::remove_imports(&out, &LEGACY_IMPORTS).unwrap();
        assert!(none.is_empty(), "{name}");
        assert_eq!(again, out);
        if removed.is_empty() {
            assert_eq!(out, src, "{name}: changed without removing anything");
        }
    }
}

#[test]
fn flakes_of_the_corpus() {
    let Some(root) = corpus() else { return };
    let mut report = String::new();
    for (name, src) in nix_files(&root.join("flake")) {
        let schema = flake::schema(&src);
        let supported = flake::is_supported(&src);
        let config = flake::configuration_name(&src);
        let channel = flake::channel(&src);
        report.push_str(&format!(
            "{name}: schema={schema} supported={supported} configuration={config} channel={channel:?} customized={}\n",
            flake::wires_customized(&src)
        ));
        for target in [Channel::Main, Channel::Testing] {
            match flake::rewrite_channel(&src, target) {
                Ok(Some(out)) => {
                    assert!(supported, "{name}");
                    nix_parse(&out).unwrap_or_else(|e| panic!("{name}: {e}"));
                    assert_eq!(
                        flake::rewrite_channel(&out, target),
                        Ok(None),
                        "{name}: not idempotent"
                    );
                    // Seules les deux lignes d'URL changent.
                    let changed = src.lines().zip(out.lines()).filter(|(a, b)| a != b).count();
                    assert!(changed <= 2, "{name}: {changed} lines changed");
                    assert_eq!(src.lines().count(), out.lines().count());
                    assert_eq!(flake::schema(&out), schema);
                    report.push_str(&format!("  → {target:?}: rewritten\n"));
                }
                Ok(None) => report.push_str(&format!("  → {target:?}: unchanged\n")),
                Err(e) => {
                    if !supported {
                        assert_eq!(e, FlakeError::UnsupportedSchema(schema), "{name}");
                    }
                    report.push_str(&format!("  → {target:?}: refused ({e})\n"));
                }
            }
        }
    }
    // GLF-FLAKE-SCHEMA inconnu : jamais réécrit (§4.5).
    let unknown = std::fs::read_to_string(root.join("flake/glfos-schema3-unknown.nix")).unwrap();
    assert!(!flake::is_supported(&unknown));
    for target in [Channel::Main, Channel::Testing] {
        assert_eq!(
            flake::rewrite_channel(&unknown, target),
            Err(FlakeError::UnsupportedSchema(3))
        );
    }
    insta::assert_snapshot!("flakes", report);
}

#[test]
fn unknown_flake_schemas_are_never_written() {
    for schema in [0u32, 1, 3, 4, 10, 99] {
        let src = format!(
            "# GLF-FLAKE-SCHEMA: {schema}\n{{\n  inputs = {{\n    glf-channels.url = \"{}\";\n    glf.url = \"{}\";\n  }};\n}}\n",
            Channel::Main.channels_url(),
            Channel::Main.glf_url()
        );
        assert!(!flake::is_supported(&src), "{schema}");
        assert_eq!(
            flake::rewrite_channel(&src, Channel::Testing),
            Err(FlakeError::UnsupportedSchema(schema))
        );
    }
    // Sans en-tête : lu comme 1 (glf-update), donc refusé.
    assert_eq!(flake::schema("{ }"), 1);
    assert!(!flake::is_supported("{ }"));
}

#[test]
fn hardware_configuration_migration_candidates() {
    let Some(root) = corpus() else { return };
    let mut report = String::new();
    for (name, src) in nix_files(&root.join("hardware-configuration")) {
        let all = blocks::file_systems(&src).unwrap_or_else(|e| panic!("{name}: {e}"));
        let candidates = blocks::migration_candidates(&src).unwrap();
        let points: Vec<&str> = candidates.iter().map(|b| b.mount_point.as_str()).collect();
        for b in &candidates {
            assert!(!b.is_system(), "{name}: {} proposed", b.mount_point);
        }
        report.push_str(&format!(
            "{name}: all={:?} candidates={points:?}\n",
            all.iter()
                .map(|b| b.mount_point.as_str())
                .collect::<Vec<_>>()
        ));
        if points.is_empty() {
            continue;
        }
        let out = blocks::remove_file_systems(&src, &points).unwrap();
        nix_parse(&out).unwrap_or_else(|e| panic!("{name}: {e}\n{out}"));
        let left = blocks::file_systems(&out).unwrap();
        assert!(left.iter().all(|b| b.is_system()), "{name}");
        assert_eq!(
            left.len(),
            all.iter().filter(|b| b.is_system()).count(),
            "{name}: system mounts lost"
        );
        assert!(blocks::migration_candidates(&out).unwrap().is_empty());
        // Un second retrait des mêmes points de montage est refusé : le plan
        // ne correspond plus au fichier.
        assert!(blocks::remove_file_systems(&out, &points).is_err());
        // Retrait un par un = retrait global.
        let mut step = src.clone();
        for p in &points {
            step = blocks::remove_file_systems(&step, &[p]).unwrap();
        }
        assert_eq!(step, out, "{name}");
        insta::assert_snapshot!(format!("hardware-{name}"), out);
    }
    insta::assert_snapshot!("hardware-candidates", report);
}

#[test]
fn customized_regions_of_the_corpus() {
    let Some(root) = corpus() else { return };
    let mut report = String::new();
    for (name, src) in nix_files(&root.join("customized")) {
        let managed = regions::find(&src, RegionKind::Managed).is_some();
        let persistent = regions::find(&src, RegionKind::Persistent).is_some();
        report.push_str(&format!(
            "{name}: managed={managed} persistent={persistent}\n"
        ));
        let outside = regions::lines_outside(&src);
        for kind in [RegionKind::Managed, RegionKind::Persistent] {
            let Some(body) = regions::body(&src, kind) else {
                assert!(regions::replace(&src, kind, &regions::render(kind, "")).is_none());
                continue;
            };
            // Réécrire la région avec son propre contenu ne change rien.
            let same = regions::replace(&src, kind, &regions::render(kind, body)).unwrap();
            assert_eq!(same, src, "{name}: {kind:?} not stable");
            // Nouveau contenu : le reste du fichier est gardé à l'octet près.
            let new = regions::render(kind, "  glf.test.value = true;\n");
            let out = regions::replace(&src, kind, &new).unwrap();
            assert_eq!(regions::lines_outside(&out), outside, "{name}");
            assert_eq!(
                regions::body(&out, kind),
                Some("  glf.test.value = true;\n")
            );
            assert_eq!(regions::replace(&out, kind, &new).unwrap(), out);
            nix_parse(&out).unwrap_or_else(|e| panic!("{name} {kind:?}: {e}\n{out}"));
        }
    }
    insta::assert_snapshot!("customized-regions", report);
}

#[test]
fn corpus_files_all_parse_with_rnix_like_nix() {
    let Some(root) = corpus() else { return };
    for dir in [
        "configuration",
        "flake",
        "customConfig-default",
        "firewall",
        "samba",
        "hardware-configuration",
        "customized",
        "customizer-state",
    ] {
        for (name, src) in nix_files(&root.join(dir)) {
            assert!(
                glfos_nix::validate::check_syntax(&src).is_ok(),
                "{dir}/{name}: rnix refuses a file accepted by nix-instantiate"
            );
        }
    }
}
