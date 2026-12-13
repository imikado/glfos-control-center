//! Propriétés de l'insertion de `./GLF-Apps` (spec §4.6, §8.2) sur des
//! `customConfig/default.nix` générés : insertion idempotente, jamais en
//! double, anciens imports retirés, contenu de l'utilisateur gardé.
//! Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use glfos_nix::imports::{self, Insertion, LEGACY_IMPORTS};
use glfos_nix::NixDocument;
use proptest::prelude::*;

/// Un attribut « utilisateur » : clé simple, valeur littérale, commentaire.
fn user_attr() -> impl Strategy<Value = String> {
    (
        "[a-z][a-zA-Z0-9]{0,8}(\\.[a-z][a-zA-Z0-9]{0,8}){0,2}",
        prop_oneof![
            Just("true".to_owned()),
            "[0-9]{1,4}",
            "\"[a-z ./${}]{0,12}\"".prop_map(|s| s.replace("${", "\\${")),
            Just("[ pkgs.htop ]".to_owned()),
        ],
        proptest::option::of("# [a-zA-Z ./{}\\[\\]=;]{0,20}"),
    )
        .prop_map(|(k, v, c)| match c {
            Some(c) => format!("  {c}\n  {k} = {v};\n"),
            None => format!("  {k} = {v};\n"),
        })
}

fn import_item() -> impl Strategy<Value = String> {
    prop_oneof![
        proptest::sample::select(LEGACY_IMPORTS.to_vec()).prop_map(str::to_owned),
        "\\./[a-z]{1,8}\\.nix",
        Just("./GLF-Apps".to_owned()),
    ]
}

/// Module : arguments, `let … in` facultatif, attributs, `imports`
/// facultatif placé n'importe où.
fn module() -> impl Strategy<Value = String> {
    (
        any::<bool>(),
        proptest::collection::vec(user_attr(), 0..5),
        proptest::option::of((
            proptest::collection::vec(import_item(), 0..5),
            any::<bool>(),
        )),
        0usize..5,
    )
        .prop_map(|(with_let, attrs, imports, at)| {
            let mut body: Vec<String> = attrs;
            if let Some((items, multiline)) = imports {
                let mut seen = std::collections::BTreeSet::new();
                let items: Vec<_> = items
                    .into_iter()
                    .filter(|i| seen.insert(i.clone()))
                    .collect();
                let list = if multiline {
                    let lines: String = items.iter().map(|i| format!("    {i}\n")).collect();
                    format!("  imports = [\n{lines}  ];\n")
                } else {
                    format!("  imports = [ {} ];\n", items.join(" "))
                };
                body.insert(at.min(body.len()), list);
            }
            let head = if with_let {
                "{ lib, config, pkgs, pkgs-unstable, ... }:\n\nlet\n  x = 1;\nin\n"
            } else {
                "{ lib, config, pkgs, pkgs-unstable, ... }:\n\n"
            };
            format!(
                "{head}{{\n{}\n  # Add your custom configuration here ↓\n}}\n",
                body.concat()
            )
        })
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(400) })]

    #[test]
    fn update_is_idempotent_and_complete(src in module()) {
        prop_assume!(NixDocument::parse(&src).is_ok());
        let up = imports::update(&src, &LEGACY_IMPORTS).unwrap();
        let out = &up.content;
        prop_assert!(NixDocument::parse(out).is_ok(), "{out}");
        let state = imports::inspect(out).unwrap();
        prop_assert!(state.glf_apps);
        prop_assert!(state.legacy.is_empty());
        prop_assert_eq!(state.insertion, None);
        prop_assert_eq!(out.matches("./GLF-Apps").count(), 1, "{}", out);
        let again = imports::update(out, &LEGACY_IMPORTS).unwrap();
        prop_assert!(!again.changed());
        prop_assert_eq!(&again.content, out);
        // L'utilisateur garde ses attributs et ses autres imports.
        for line in src.lines() {
            let t = line.trim();
            if t.is_empty() || t.contains("imports") || t == "];" {
                continue;
            }
            if t.starts_with("./") {
                if !LEGACY_IMPORTS.contains(&t) {
                    prop_assert!(out.contains(t), "lost import {t}");
                }
                continue;
            }
            prop_assert!(out.contains(line), "lost line {line:?}\n{out}");
        }
    }

    #[test]
    fn ensure_then_inspect(src in module()) {
        prop_assume!(NixDocument::parse(&src).is_ok());
        let before = imports::inspect(&src).unwrap();
        let out = imports::ensure_glf_apps(&src).unwrap();
        if before.glf_apps {
            prop_assert_eq!(&out, &src);
        } else {
            let expected_kind = if src.contains("imports") {
                Insertion::PrependToList
            } else {
                Insertion::CreateAttribute
            };
            prop_assert_eq!(before.insertion, Some(expected_kind));
            prop_assert!(out.contains(imports::GLF_APPS_COMMENT));
        }
        prop_assert!(imports::has_glf_apps(&out).unwrap());
        prop_assert_eq!(imports::ensure_glf_apps(&out).unwrap(), out);
    }
}
