//! Aides communes des tests boîte noire de `glfos-customized` (TEST-13).
//! Les fichiers viennent de `tests/corpus/` (TEST-00) : jamais de donnée réelle.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use glfos_customized::state::State;
use glfos_customized::writer::{plan_managed, plan_persistent, Edit, EditError, ManagedInput};
use glfos_customized::{AdvancedCatalog, Catalog};
use serde_json::{json, Value};

/// Racine du corpus.
pub fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus")
}

/// Contenu d'un fichier du corpus (chemin relatif à `tests/corpus/`).
pub fn corpus(rel: &str) -> String {
    let path = corpus_dir().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// JSON du corpus.
pub fn corpus_json(rel: &str) -> Value {
    serde_json::from_str(&corpus(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// Noms (sans extension) des fichiers d'un dossier du corpus, triés.
pub fn corpus_names(dir: &str, extension: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(corpus_dir().join(dir))
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(&format!(".{extension}"))
                .map(str::to_owned)
        })
        .collect();
    names.sort();
    names
}

/// Catalogue des groupes publié par glf-os (corpus).
pub fn catalog() -> Catalog {
    Catalog::parse(&corpus("customizer-catalog/catalog.json")).expect("catalogue du corpus")
}

/// Catalogue avancé sans comptes (celui de l'installation de référence).
pub fn advanced() -> AdvancedCatalog {
    AdvancedCatalog::parse(&corpus("customizer-catalog/advanced-without-accounts.json"))
        .expect("catalogue avancé du corpus")
        .0
}

/// Catalogue avancé complet (nom de machine et comptes).
pub fn advanced_with_accounts() -> AdvancedCatalog {
    AdvancedCatalog::parse(&corpus("customizer-catalog/advanced.json"))
        .expect("catalogue avancé du corpus")
        .0
}

/// `State` sous la forme JSON des fichiers `expected/legacy/…/parse-*`.
pub fn state_json(state: &State) -> Value {
    let accounts =
        |m: &std::collections::BTreeMap<String, glfos_customized::accounts::ManagedAccount>| {
            let mut out = serde_json::Map::new();
            for (name, a) in m {
                out.insert(
                    name.clone(),
                    json!({
                        "admin": a.admin,
                        "description": a.description,
                        "groups": a.groups.iter().collect::<Vec<_>>(),
                    }),
                );
            }
            Value::Object(out)
        };
    json!({
        "profile": state.profile,
        "desktop": state.desktop,
        "overrides": state.overrides,
        "advanced": { "mode": state.advanced.mode, "values": state.advanced.values },
        "advanced_block": state.advanced_block,
        "accounts": {
            "managed": accounts(&state.accounts.managed),
            "untracked": accounts(&state.accounts.untracked),
            "extra_groups": state.accounts.extra_groups.iter()
                .map(|(k, v)| (k.clone(), v.iter().collect::<Vec<_>>()))
                .collect::<std::collections::BTreeMap<_, _>>(),
        },
    })
}

/// Surcharges sous la forme attendue par `ManagedInput`.
pub fn overrides(items: &[(&str, bool)]) -> Vec<(String, bool)> {
    items.iter().map(|(p, v)| ((*p).to_owned(), *v)).collect()
}

/// Écrit la région gérée dans `existing` et rend le fichier complet.
pub fn write_managed(
    existing: Option<&str>,
    profile: &str,
    desktop: &str,
    overrides: &[(String, bool)],
    advanced: &[(String, String)],
) -> Result<String, EditError> {
    let input = ManagedInput {
        profile,
        desktop,
        overrides,
        advanced,
    };
    let edit = plan_managed(existing, &input)?;
    Ok(edit.apply(existing).expect("une édition applicable"))
}

/// Applique une édition de la région persistante (`None` : rien à faire).
pub fn write_persistent(existing: &str, body: Option<&str>) -> Result<String, EditError> {
    match plan_persistent(Some(existing), body)? {
        Some(edit) => Ok(edit.apply(Some(existing)).expect("une édition applicable")),
        None => Ok(existing.to_owned()),
    }
}

/// Le texte est du Nix syntaxiquement valide.
pub fn assert_parses(text: &str) {
    glfos_nix::NixDocument::parse(text).unwrap_or_else(|e| panic!("Nix invalide : {e}\n{text}"));
}

/// Vrai si l'édition est une écriture complète du fichier.
pub fn is_whole(edit: &Edit) -> bool {
    matches!(edit, Edit::Whole(_))
}

/// Passe le texte à `nix-instantiate --parse` (détecte aussi les attributs
/// définis deux fois, que l'analyseur de `glfos-nix` ne voit pas). `None` si
/// `nix-instantiate` n'est pas disponible ; sinon `Ok(())` ou le message d'erreur.
pub fn nix_parse(text: &str) -> Option<Result<(), String>> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("nix-instantiate")
        .args(["--parse", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(text.as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    Some(if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    })
}

/// Échoue si `nix-instantiate --parse` refuse le texte (sans effet si l'outil manque).
pub fn assert_nix_valid(text: &str) {
    if let Some(Err(e)) = nix_parse(text) {
        panic!("nix-instantiate --parse refuse le fichier :\n{e}\n---\n{text}");
    }
}

/// Texte hors des régions gérées (marqueurs et contenu retirés).
pub fn outside_regions(text: &str) -> String {
    use glfos_nix::regions::{find, RegionKind};
    let mut out = text.to_owned();
    for kind in [RegionKind::Managed, RegionKind::Persistent] {
        if let Some(r) = find(&out, kind) {
            out.replace_range(r.range, "");
        }
    }
    out
}

/// `no-markers.nix` sans les lignes `glf.*` que la région écrit aussi : même forme
/// (fichier sans marqueurs, réglages à la main), sans doublon (BUG-TEST-13-001,
/// corrigé par un refus).
pub fn no_markers_variant() -> String {
    let text = corpus("customized/no-markers.nix");
    let out: String = text
        .lines()
        .map(|l| match l.trim_start() {
            t if t.starts_with("glf.profile") => "  services.flatpak.enable = true;",
            t if t.starts_with("glf.") => "  programs.git.enable = true;",
            _ => l,
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("{out}\n")
}
