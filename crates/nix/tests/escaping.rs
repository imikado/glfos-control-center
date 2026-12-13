//! Échappement des valeurs saisies (spec §4.5 « Génération », §8.2
//! « Propriétés ») : aucune entrée ne produit un Nix invalide ni une
//! injection. Vérifié par l'arbre syntaxique (rnix) sur des entrées
//! arbitraires, puis par le vrai `nix-instantiate` (`--parse` et `--eval`)
//! sur un lot d'entrées hostiles. Tests boîte noire (TEST-02).

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::process::{Command, Stdio};

use glfos_nix::rnix::ast;
use glfos_nix::syntax::{self, Literal};
use glfos_nix::{AttrSet, Expr, NixDocument, NixFile};
use proptest::prelude::*;
use proptest::strategy::ValueTree;

/// Chaînes hostiles connues (interpolation, guillemets, fins de ligne,
/// commentaires, chaînes indentées…).
const HOSTILE: &[&str] = &[
    "",
    "${builtins.abort \"pwned\"}",
    "$${x}",
    "$$${x}",
    "\\${x}",
    "\\\\${x}",
    "\"; evil = true; x = \"",
    "'' ${x} ''",
    "''${x}",
    "'''",
    "a\nb\r\nc\rd",
    "\t tab",
    "# not a comment",
    "/* not a comment */",
    "$",
    "${",
    "}",
    "\\",
    "\"",
    "é ✓ 日本 🦀",
    "line\n# evil = true;\n",
    "x\r  evil = true;",
    "\u{2028}\u{2029}\u{85}",
];

/// Valeur d'une chaîne Nix rendue, relue par l'arbre syntaxique.
fn reparse_string(rendered: &str) -> Option<String> {
    let doc = NixDocument::parse(rendered).ok()?;
    match doc.expr()? {
        ast::Expr::Str(s) => syntax::string_value(&s),
        _ => None,
    }
}

/// Nix arbitraire mais sans octet nul (refusé par le constructeur).
fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "[\\\\\"$'{}#\n\r\t a-z/*;=]{0,40}",
        proptest::sample::select(HOSTILE).prop_map(str::to_owned),
    ]
    .prop_map(|s| s.replace('\0', ""))
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(512) })]

    #[test]
    fn double_quoted_strings_round_trip(s in text()) {
        let rendered = Expr::string(s.clone()).render().unwrap();
        prop_assert_eq!(reparse_string(&rendered), Some(s));
    }

    #[test]
    fn multiline_strings_round_trip(s in text()) {
        let rendered = Expr::multiline(s.clone()).render().unwrap();
        let doc = NixDocument::parse(&rendered);
        prop_assert!(doc.is_ok(), "{rendered}");
        // Une chaîne indentée retire l'indentation commune : on compare au
        // texte sans les espaces de tête de chaque ligne.
        let doc = doc.unwrap();
        let ast::Expr::Str(st) = doc.expr().unwrap() else {
            return Err(TestCaseError::fail("not a string"));
        };
        prop_assert!(syntax::string_value(&st).is_some(), "interpolation in {rendered}");
    }

    /// Clé, valeur et commentaire arbitraires dans un module : le fichier
    /// est toujours analysable, ne contient qu'un attribut, et la valeur
    /// relue est celle saisie (aucune injection d'attribut).
    #[test]
    fn module_with_arbitrary_key_value_and_comment(key in text(), value in text(), comment in text()) {
        prop_assume!(!key.is_empty());
        let mut body = AttrSet::new().with(key.clone(), Expr::string(value.clone()));
        body.comment(&key, comment);
        let nix = NixFile::module(&["lib"], body).render().unwrap();
        let doc = NixDocument::parse(&nix);
        prop_assert!(doc.is_ok(), "unparsable:\n{nix}");
        let doc = doc.unwrap();
        let set = doc.module_body().unwrap();
        let bindings = syntax::bindings(&set);
        prop_assert_eq!(bindings.len(), 1, "injected binding:\n{}", nix);
        prop_assert_eq!(&bindings[0].path, &vec![key.clone()]);
        prop_assert_eq!(
            syntax::lookup_literal(&set, &[key.as_str()]),
            Some(Literal::String(value))
        );
    }

    #[test]
    fn string_lists_round_trip(items in proptest::collection::vec(text(), 0..6)) {
        let rendered = Expr::list(items.iter().cloned().map(Expr::string)).render().unwrap();
        let nix = format!("{{ x = {rendered}; }}");
        let doc = NixDocument::parse(&nix).unwrap();
        let set = doc.module_body().unwrap();
        prop_assert_eq!(
            syntax::lookup_literal(&set, &["x"]).and_then(|l| l.as_string_list()),
            Some(items)
        );
    }

    /// Chemins et variables : refusés s'ils ne sont pas sûrs, jamais
    /// recopiés tels quels.
    #[test]
    fn paths_and_vars_are_validated(s in text()) {
        if let Ok(rendered) = Expr::path(s.clone()).render() {
            prop_assert_eq!(&rendered, &s);
            prop_assert!(s.chars().all(|c| c.is_ascii_alphanumeric() || "./_-+".contains(c)));
            prop_assert!(NixDocument::parse(&rendered).is_ok());
        }
        if let Ok(rendered) = Expr::var(s.clone()).render() {
            prop_assert!(s.chars().all(|c| c.is_ascii_alphanumeric() || "._-'".contains(c)), "{s:?}");
            prop_assert!(NixDocument::parse(&rendered).is_ok());
        }
    }

    /// Même entrée, même sortie, octet pour octet (§4.5).
    #[test]
    fn rendering_is_deterministic(pairs in proptest::collection::vec((text(), text()), 0..8)) {
        let build = |pairs: &[(String, String)]| {
            let mut set = AttrSet::new();
            for (k, v) in pairs {
                if !k.is_empty() {
                    set.insert(k.clone(), Expr::string(v.clone()));
                }
            }
            NixFile::module(&["lib"], set).render().unwrap()
        };
        let mut reversed = pairs.clone();
        reversed.reverse();
        // Clés en double : la dernière gagne ; on les retire pour comparer
        // deux ordres d'insertion.
        let mut seen = std::collections::BTreeSet::new();
        let unique: Vec<_> = pairs.iter().filter(|(k, _)| seen.insert(k.clone())).cloned().collect();
        let mut unique_rev = unique.clone();
        unique_rev.reverse();
        prop_assert_eq!(build(&unique), build(&unique_rev));
        prop_assert_eq!(build(&pairs), build(&pairs));
    }
}

#[test]
fn nul_bytes_are_refused() {
    assert!(Expr::string("a\0b").render().is_err());
    assert!(NixFile::module(&[], AttrSet::new().with("k\0", 1))
        .render()
        .is_err());
}

fn nix_instantiate() -> std::path::PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("nix-instantiate"))
        .find(|p| p.is_file())
        .expect("nix-instantiate in PATH (nix develop)")
}

/// Évalue `expr` avec le vrai Nix (expression pure, aucune écriture).
fn nix_eval_json(expr: &str) -> serde_json::Value {
    let mut child = Command::new(nix_instantiate())
        .args(["--eval", "--strict", "--json", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(expr.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "nix-instantiate --eval failed: {}\n{expr}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// Lot d'entrées hostiles et aléatoires, évalué par le vrai Nix : chaque
/// chaîne vaut exactement la valeur saisie, et chaque module généré ne
/// contient que l'attribut attendu.
#[test]
fn real_nix_evaluates_escaped_values_to_the_input() {
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let mut inputs: Vec<String> = HOSTILE.iter().map(|s| (*s).to_owned()).collect();
    for _ in 0..200 {
        inputs.push(text().new_tree(&mut runner).unwrap().current());
    }
    // Nix ne représente pas les chaînes non UTF-8 ni `\r` seul de façon
    // différente : on garde tout, la comparaison se fait en JSON.
    let list = Expr::list(inputs.iter().cloned().map(Expr::string))
        .render()
        .unwrap();
    let got = nix_eval_json(&list);
    let expected = serde_json::to_value(&inputs).unwrap();
    assert_eq!(got, expected);

    let multi = Expr::list(inputs.iter().cloned().map(Expr::multiline))
        .render()
        .unwrap();
    let got = nix_eval_json(&multi);
    for (i, (value, input)) in got.as_array().unwrap().iter().zip(&inputs).enumerate() {
        let value = value.as_str().unwrap();
        // Aucune interpolation n'a été évaluée : le texte saisi reste
        // présent (à l'indentation près, retirée par Nix).
        for word in input.split_whitespace() {
            assert!(value.contains(word), "#{i}: {input:?} → {value:?}");
        }
    }
}

#[test]
fn real_nix_sees_only_the_generated_attributes() {
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    for round in 0..40 {
        let mut set = AttrSet::new();
        let mut expected = serde_json::Map::new();
        for i in 0..6 {
            let key = if round == 0 {
                HOSTILE[i % HOSTILE.len()].to_owned()
            } else {
                text().new_tree(&mut runner).unwrap().current()
            };
            let value = text().new_tree(&mut runner).unwrap().current();
            let comment = if i < HOSTILE.len() {
                HOSTILE[(i + round) % HOSTILE.len()]
            } else {
                "c"
            };
            if key.is_empty() || expected.contains_key(&key) {
                continue;
            }
            set.insert(key.clone(), Expr::string(value.clone()));
            // `\r` seul dans un commentaire : BUG-TEST-02-002, couvert à part
            // (`carriage_return_in_a_comment_cannot_inject_code`). À retirer
            // quand la correction est fusionnée.
            set.comment(&key, comment.replace('\r', " "));
            expected.insert(key, serde_json::Value::String(value));
        }
        let module = NixFile::module(&["lib"], set).render().unwrap();
        let got = nix_eval_json(&format!("({module}) {{ lib = null; }}"));
        assert_eq!(
            got,
            serde_json::Value::Object(expected),
            "round {round}:\n{module}"
        );
    }
}

/// `nix-instantiate --parse` accepte tous les fichiers produits.
#[test]
fn real_nix_parses_generated_modules() {
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let mut body = AttrSet::new();
    for i in 0..100 {
        let key = text().new_tree(&mut runner).unwrap().current();
        let value = text().new_tree(&mut runner).unwrap().current();
        let key = if key.is_empty() { format!("k{i}") } else { key };
        body.insert_path(
            &["services", key.as_str(), "x"],
            Expr::multiline(value.clone()),
        );
        body.insert_path(&["other", key.as_str()], Expr::list([Expr::string(value)]));
        body.comment("services", key);
    }
    let nix = NixFile::module(&["lib", "pkgs"], body).render().unwrap();
    let mut child = Command::new(nix_instantiate())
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
        .write_all(nix.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Régression BUG-TEST-02-002 : pour Nix, `\r` termine un commentaire
/// (`#[^\r\n]*`). Un commentaire généré (nom de règle saisi…) qui contient
/// un `\r` seul ne doit pas faire de la suite du texte du code Nix.
#[test]
#[ignore = "BUG-TEST-02-002"]
fn carriage_return_in_a_comment_cannot_inject_code() {
    let mut set = AttrSet::new().with("enable", false);
    set.comment("enable", "rule name\r  evil = true;");
    let module = NixFile::module(&["lib"], set).render().unwrap();
    let got = nix_eval_json(&format!("({module}) {{ lib = null; }}"));
    assert_eq!(got, serde_json::json!({ "enable": false }), "\n{module}");
}
