//! Import de `./GLF-Apps` dans `customConfig/default.nix` (spec §4.6).
//!
//! Remplace les deux insertions des anciennes applications
//! (nix-firewall-mngt `inject_firewall_import`, glfos-nix-samba
//! `fix_requirements`), qui travaillaient par expressions régulières. Ici,
//! tout passe par l'arbre syntaxique : on localise l'attrset renvoyé par le
//! module (en traversant `let … in`), puis :
//!
//! | Situation | Action |
//! |---|---|
//! | `imports = [ … ];` (liste littérale) | `./GLF-Apps` ajouté en tête de la liste |
//! | pas d'`imports` (cas de l'installeur) | attribut `imports` créé en première position |
//! | `imports` calculé, corps en `lib.mkMerge`, fichier illisible… | refus motivé ([`ImportError`]) : la ligne est à ajouter à la main ([`MANUAL_LINE`]) |
//!
//! Le retrait des anciens imports ([`LEGACY_IMPORTS`]) se fait élément par
//! élément, ligne par ligne. Tout le reste du fichier est conservé **à
//! l'octet près**, commentaires compris. Les opérations sont idempotentes.
//!
//! ```
//! use glfos_nix::imports;
//!
//! let before = "{ lib, ... }:\n\n{\n  environment.systemPackages = [ ];\n}\n";
//! let after = imports::ensure_glf_apps(before).unwrap();
//! assert_eq!(after, format!(
//!     "{{ lib, ... }}:\n\n{{\n  {}\n  imports = [ ./GLF-Apps ];\n\n  environment.systemPackages = [ ];\n}}\n",
//!     imports::GLF_APPS_COMMENT,
//! ));
//! assert_eq!(imports::ensure_glf_apps(&after).unwrap(), after); // idempotent
//! ```

use std::ops::Range;

use glfos_core::contract::NixEvaluator;
use rnix::ast::{self, HasEntry};
use rowan::ast::AstNode;

use crate::builder::{AttrSet, BuildError, Expr, NixFile};
use crate::header::Header;
use crate::syntax::{self, BodyError, NixDocument, SyntaxError};
use crate::text::{self, Edit};
use crate::validate::{self, ValidationError};

/// Chemin importé par `customConfig/default.nix`.
pub const GLF_APPS_IMPORT: &str = "./GLF-Apps";

/// Commentaire qui identifie la ligne d'import (§4.6).
pub const GLF_APPS_COMMENT: &str = "# Applications GLF OS (pare-feu, partages, disques…), géré par GLF OS Control Center : ne pas retirer";

/// Ligne à ajouter à la main quand la structure du fichier n'est pas gérée.
pub const MANUAL_LINE: &str = "imports = [ ./GLF-Apps ];";

/// Imports des anciennes applications, retirés à la migration (§4.6).
pub const LEGACY_IMPORTS: [&str; 4] = [
    "./firewall.nix",
    "./samba.nix",
    "./samba_setup.nix",
    "./samba-server.nix",
];

/// Formes reconnues de l'import de `GLF-Apps`.
const GLF_APPS_FORMS: [&str; 2] = ["./GLF-Apps", "./GLF-Apps/default.nix"];

/// Le fichier ne peut pas être modifié automatiquement. Le Control Center
/// affiche [`MANUAL_LINE`] et bloque les panneaux qui écrivent dans
/// `GLF-Apps/` (§4.6).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    /// Fichier mal formé.
    #[error(transparent)]
    Syntax(#[from] SyntaxError),
    /// Le module ne renvoie pas un attrset littéral (`lib.mkMerge`…).
    #[error(transparent)]
    Body(#[from] BodyError),
    /// `imports` n'est pas une liste littérale (`++`, `lib.optional`…).
    #[error("`imports` is computed (`{found}`), it cannot be edited automatically")]
    ComputedImports {
        /// Début de l'expression (au plus 60 caractères).
        found: String,
    },
    /// `imports` défini plusieurs fois, ou sous une forme pointée.
    #[error("`imports` is defined several times")]
    DuplicateImports,
    /// Un ancien import à retirer se trouve dans une expression calculée.
    #[error("legacy import {0} is inside a computed expression")]
    LegacyInComputedImports(String),
    /// Le résultat de l'insertion ne se relit pas comme attendu (garde-fou,
    /// ne devrait pas arriver).
    #[error("the import could not be inserted safely")]
    InsertionNotRecognised,
    /// Le fichier modifié est refusé par `nix-instantiate --parse`.
    #[error(transparent)]
    Validation(#[from] ValidationError),
}

/// Comment l'import manquant sera ajouté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Insertion {
    /// En tête de la liste `imports` existante.
    PrependToList,
    /// Nouvel attribut `imports` en première position de l'attrset.
    CreateAttribute,
}

/// État des imports de `customConfig/default.nix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportsState {
    /// `./GLF-Apps` est importé.
    pub glf_apps: bool,
    /// Si `./GLF-Apps` manque : comment il sera ajouté.
    pub insertion: Option<Insertion>,
    /// Anciens imports ([`LEGACY_IMPORTS`]) présents, dans l'ordre du fichier.
    pub legacy: Vec<String>,
}

/// Résultat de [`update`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportsUpdate {
    /// Nouveau contenu (identique à l'entrée si rien n'a changé).
    pub content: String,
    /// `./GLF-Apps` a été ajouté.
    pub added: bool,
    /// Anciens imports retirés.
    pub removed: Vec<String>,
}

impl ImportsUpdate {
    /// Vrai si le fichier change.
    pub fn changed(&self) -> bool {
        self.added || !self.removed.is_empty()
    }
}

/// Valeur de l'attribut `imports` de l'attrset renvoyé par le module.
enum ImportsValue {
    Absent,
    List {
        binding: ast::AttrpathValue,
        list: ast::List,
    },
    Computed {
        value: ast::Expr,
    },
}

fn imports_value(body: &ast::AttrSet) -> Result<ImportsValue, ImportError> {
    let found: Vec<_> = syntax::direct_bindings(body)
        .into_iter()
        .filter(|b| b.path.first().map(String::as_str) == Some("imports"))
        .collect();
    match found.as_slice() {
        [] => Ok(ImportsValue::Absent),
        [b] if b.path.len() == 1 => match &b.value {
            ast::Expr::List(list) => Ok(ImportsValue::List {
                binding: b.entries[0].clone(),
                list: list.clone(),
            }),
            other => Ok(ImportsValue::Computed {
                value: other.clone(),
            }),
        },
        _ => Err(ImportError::DuplicateImports),
    }
}

fn path_of(expr: &ast::Expr) -> Option<String> {
    syntax::path_text(expr.syntax())
}

fn is_glf_apps(expr: &ast::Expr) -> bool {
    path_of(expr).is_some_and(|p| GLF_APPS_FORMS.contains(&p.as_str()))
}

/// Vrai si `./GLF-Apps` est un élément d'une liste quelconque de `expr`.
fn contains_glf_apps(expr: &ast::Expr) -> bool {
    expr.syntax()
        .descendants()
        .filter_map(ast::List::cast)
        .any(|l| l.items().any(|i| is_glf_apps(&i)))
}

/// Chemins listés dans `expr`, à n'importe quelle profondeur.
fn paths_in(expr: &ast::Expr) -> impl Iterator<Item = String> {
    expr.syntax()
        .descendants()
        .filter_map(|n| syntax::path_text(&n))
}

fn excerpt(expr: &ast::Expr) -> String {
    expr.syntax()
        .to_string()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect()
}

/// Lit l'état des imports, sans rien modifier.
///
/// ```
/// use glfos_nix::imports::{self, Insertion};
///
/// let state = imports::inspect("{ ... }: { imports = [ ./firewall.nix ./dev.nix ]; }").unwrap();
/// assert!(!state.glf_apps);
/// assert_eq!(state.insertion, Some(Insertion::PrependToList));
/// assert_eq!(state.legacy, ["./firewall.nix"]);
///
/// let err = imports::inspect("{ lib, ... }: lib.mkMerge [ { } ]").unwrap_err();
/// assert!(matches!(err, imports::ImportError::Body(_)));
/// ```
pub fn inspect(source: &str) -> Result<ImportsState, ImportError> {
    let doc = NixDocument::parse(source)?;
    let body = doc.module_body()?;
    Ok(match imports_value(&body)? {
        ImportsValue::Absent => ImportsState {
            glf_apps: false,
            insertion: Some(Insertion::CreateAttribute),
            legacy: Vec::new(),
        },
        ImportsValue::List { list, .. } => {
            let glf_apps = list.items().any(|i| is_glf_apps(&i));
            ImportsState {
                glf_apps,
                insertion: (!glf_apps).then_some(Insertion::PrependToList),
                legacy: list
                    .items()
                    .filter_map(|i| path_of(&i))
                    .filter(|p| LEGACY_IMPORTS.contains(&p.as_str()))
                    .collect(),
            }
        }
        ImportsValue::Computed { value } => {
            if !contains_glf_apps(&value) {
                return Err(ImportError::ComputedImports {
                    found: excerpt(&value),
                });
            }
            ImportsState {
                glf_apps: true,
                insertion: None,
                legacy: paths_in(&value)
                    .filter(|p| LEGACY_IMPORTS.contains(&p.as_str()))
                    .collect(),
            }
        }
    })
}

/// Vérifie la présence de `./GLF-Apps` (`check_wiring`, §4.6). Une erreur
/// signifie que le fichier n'est pas modifiable automatiquement.
///
/// ```
/// assert_eq!(glfos_nix::imports::has_glf_apps("{ ... }: { imports = [ ./GLF-Apps ]; }"), Ok(true));
/// assert_eq!(glfos_nix::imports::has_glf_apps("{ ... }: { }"), Ok(false));
/// ```
pub fn has_glf_apps(source: &str) -> Result<bool, ImportError> {
    inspect(source).map(|state| state.glf_apps)
}

/// Ajoute `./GLF-Apps` s'il manque (insertion idempotente). Renvoie le
/// contenu inchangé s'il est déjà présent.
///
/// ```
/// use glfos_nix::imports;
///
/// let src = "{ ... }:\n{\n  imports = [\n    ./dev.nix # mes outils\n  ];\n}\n";
/// let out = imports::ensure_glf_apps(src).unwrap();
/// assert_eq!(out, format!(
///     "{{ ... }}:\n{{\n  imports = [\n    {}\n    ./GLF-Apps\n    ./dev.nix # mes outils\n  ];\n}}\n",
///     imports::GLF_APPS_COMMENT,
/// ));
///
/// let computed = "{ lib, ... }: { imports = [ ./a.nix ] ++ lib.optional true ./b.nix; }";
/// assert!(imports::ensure_glf_apps(computed).is_err());
/// ```
pub fn ensure_glf_apps(source: &str) -> Result<String, ImportError> {
    let doc = NixDocument::parse(source)?;
    let body = doc.module_body()?;
    let edits = match imports_value(&body)? {
        ImportsValue::Absent => create_attribute(source, &body),
        ImportsValue::List { binding, list } => {
            if list.items().any(|i| is_glf_apps(&i)) {
                return Ok(source.to_owned());
            }
            prepend_to_list(source, &binding, &list)
        }
        ImportsValue::Computed { value } => {
            if contains_glf_apps(&value) {
                return Ok(source.to_owned());
            }
            return Err(ImportError::ComputedImports {
                found: excerpt(&value),
            });
        }
    };
    let out = text::apply_edits(source, edits);
    // Garde-fou : le résultat doit se relire et contenir l'import.
    if !inspect(&out)?.glf_apps {
        return Err(ImportError::InsertionNotRecognised);
    }
    Ok(out)
}

fn range_of(node: &rnix::SyntaxNode) -> Range<usize> {
    syntax::byte_range(node)
}

/// Fin de la ligne de `offset` si le reste de la ligne n'est qu'espaces ou
/// commentaire `#`.
fn end_of_line_if_free(src: &str, offset: usize) -> Option<usize> {
    let le = text::line_end(src, offset);
    let rest = src[offset..le]
        .trim_end_matches('\n')
        .trim_start_matches([' ', '\t']);
    (rest.is_empty() || rest == "\r" || rest.starts_with('#')).then_some(le)
}

/// Indentation d'un nœud s'il ouvre sa ligne.
fn own_line_indent(src: &str, offset: usize) -> Option<&str> {
    let ls = text::line_start(src, offset);
    text::is_blank(&src[ls..offset]).then(|| text::indent_at(src, offset))
}

fn create_attribute(src: &str, body: &ast::AttrSet) -> Vec<Edit> {
    let Some(open) = body.l_curly_token() else {
        return Vec::new();
    };
    let open_end = usize::from(open.text_range().end());
    let first_entry = body.entries().next().map(|e| range_of(e.syntax()).start);
    let indent = first_entry
        .and_then(|o| own_line_indent(src, o))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}  ", text::indent_at(src, open_end)));
    let lines = format!("{indent}{GLF_APPS_COMMENT}\n{indent}{MANUAL_LINE}\n");
    match end_of_line_if_free(src, open_end) {
        Some(at) => {
            // Ligne vide après l'import, sauf si l'attrset se ferme juste
            // après ou si une ligne vide suit déjà.
            let next = src[at..text::line_end(src, at)].trim();
            let blank = if next.is_empty() || next.starts_with('}') {
                ""
            } else {
                "\n"
            };
            vec![Edit::insert(at, format!("{lines}{blank}"))]
        }
        None => {
            // `{ a = 1; … }` sur une ligne : l'import passe sur ses propres
            // lignes, le contenu qui suivait l'accolade reprend à la ligne
            // (seuls les espaces après l'accolade sont remplacés).
            let after = &src[open_end..];
            let ws = after.len() - after.trim_start_matches([' ', '\t']).len();
            vec![Edit {
                range: open_end..open_end + ws,
                text: format!("\n{lines}{indent}"),
            }]
        }
    }
}

fn prepend_to_list(src: &str, binding: &ast::AttrpathValue, list: &ast::List) -> Vec<Edit> {
    let (Some(open), Some(close)) = (list.l_brack_token(), list.r_brack_token()) else {
        return Vec::new();
    };
    let open_end = usize::from(open.text_range().end());
    let close_start = usize::from(close.text_range().start());
    let binding_start = range_of(binding.syntax()).start;
    let mut edits = Vec::new();
    let comment_above = |edits: &mut Vec<Edit>| {
        if let Some(indent) = own_line_indent(src, binding_start) {
            let ls = text::line_start(src, binding_start);
            edits.push(Edit::insert(ls, format!("{indent}{GLF_APPS_COMMENT}\n")));
        }
    };
    let inner = &src[open_end..close_start];
    if inner.trim().is_empty() {
        // `[]`, `[ ]`, ou liste vide sur plusieurs lignes.
        comment_above(&mut edits);
        edits.push(Edit {
            range: open_end..close_start,
            text: format!(" {GLF_APPS_IMPORT} "),
        });
        return edits;
    }
    match end_of_line_if_free(src, open_end).filter(|_| inner.contains('\n')) {
        Some(at) => {
            let indent = list
                .items()
                .next()
                .and_then(|i| own_line_indent(src, range_of(i.syntax()).start))
                .filter(|i| !i.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{}  ", text::indent_at(src, binding_start)));
            edits.push(Edit::insert(
                at,
                format!("{indent}{GLF_APPS_COMMENT}\n{indent}{GLF_APPS_IMPORT}\n"),
            ));
        }
        None => {
            comment_above(&mut edits);
            edits.push(Edit::insert(open_end, format!(" {GLF_APPS_IMPORT}")));
        }
    }
    edits
}

/// Retire les imports `paths` (en pratique [`LEGACY_IMPORTS`]) de la liste
/// `imports`, ligne par ligne. Si la liste ne contenait que ces imports,
/// l'attribut `imports` entier est retiré. Renvoie le nouveau contenu et les
/// imports effectivement retirés.
///
/// ```
/// use glfos_nix::imports::{self, LEGACY_IMPORTS};
///
/// let src = "{ ... }:\n{\n  imports = [\n    ./dev.nix\n    ./firewall.nix\n  ];\n}\n";
/// let (out, removed) = imports::remove_imports(src, &LEGACY_IMPORTS).unwrap();
/// assert_eq!(out, "{ ... }:\n{\n  imports = [\n    ./dev.nix\n  ];\n}\n");
/// assert_eq!(removed, ["./firewall.nix"]);
///
/// let only = "{ ... }:\n{\n  a = 1;\n  imports = [ ./samba.nix ./samba_setup.nix ];\n}\n";
/// let (out, _) = imports::remove_imports(only, &LEGACY_IMPORTS).unwrap();
/// assert_eq!(out, "{ ... }:\n{\n  a = 1;\n}\n");
/// ```
pub fn remove_imports(source: &str, paths: &[&str]) -> Result<(String, Vec<String>), ImportError> {
    let doc = NixDocument::parse(source)?;
    let body = doc.module_body()?;
    match imports_value(&body)? {
        ImportsValue::Absent => Ok((source.to_owned(), Vec::new())),
        ImportsValue::Computed { value } => {
            match paths_in(&value).find(|p| paths.contains(&p.as_str())) {
                Some(p) => Err(ImportError::LegacyInComputedImports(p)),
                None => Ok((source.to_owned(), Vec::new())),
            }
        }
        ImportsValue::List { binding, list } => {
            let items: Vec<ast::Expr> = list.items().collect();
            let matching: Vec<&ast::Expr> = items
                .iter()
                .filter(|i| path_of(i).is_some_and(|p| paths.contains(&p.as_str())))
                .collect();
            if matching.is_empty() {
                return Ok((source.to_owned(), Vec::new()));
            }
            let removed: Vec<String> = matching.iter().filter_map(|i| path_of(i)).collect();
            let edits = if matching.len() == items.len() {
                vec![Edit::delete(text::removal_range(
                    source,
                    range_of(binding.syntax()),
                ))]
            } else {
                matching
                    .iter()
                    .map(|i| Edit::delete(text::removal_range(source, range_of(i.syntax()))))
                    .collect()
            };
            let out = text::apply_edits(source, edits);
            NixDocument::parse(&out)?;
            Ok((out, removed))
        }
    }
}

/// Mise à jour complète de la migration (§4.6, étape 3) : retrait des
/// imports `remove`, puis ajout de `./GLF-Apps`. Idempotente.
///
/// ```
/// use glfos_nix::imports::{self, LEGACY_IMPORTS};
///
/// let src = "{ ... }:\n{\n  environment.systemPackages = [ ];\n\n  imports=[\n    ./samba.nix\n  ];\n}\n";
/// let up = imports::update(src, &LEGACY_IMPORTS).unwrap();
/// assert!(up.added);
/// assert_eq!(up.removed, ["./samba.nix"]);
/// assert!(up.content.contains("  imports = [ ./GLF-Apps ];\n"));
/// assert!(!up.content.contains("samba"));
/// assert!(!imports::update(&up.content, &LEGACY_IMPORTS).unwrap().changed());
/// ```
pub fn update(source: &str, remove: &[&str]) -> Result<ImportsUpdate, ImportError> {
    let (without, removed) = remove_imports(source, remove)?;
    let had = has_glf_apps(&without)?;
    let content = if had {
        without
    } else {
        ensure_glf_apps(&without)?
    };
    Ok(ImportsUpdate {
        content,
        added: !had,
        removed,
    })
}

/// [`update`], puis validation du résultat par `nix-instantiate --parse`
/// (port [`NixEvaluator`]). En cas d'échec, rien n'est à écrire. Si rien ne
/// change, l'évaluateur n'est pas appelé.
///
/// ```
/// use glfos_core::contract::NixEvaluator;
/// use glfos_core::PortError;
/// use glfos_nix::imports;
///
/// struct Refuses;
/// impl NixEvaluator for Refuses {
///     fn parse_check(&self, _: &str) -> Result<(), PortError> {
///         Err(PortError::Parse { what: "default.nix".into(), message: "nope".into() })
///     }
///     fn eval_json(&self, _: &str) -> Result<serde_json::Value, PortError> {
///         Err(PortError::NotImplemented("eval_json"))
///     }
///     fn toplevel_drv_path(&self, _: &std::path::Path, _: &str) -> Result<String, PortError> {
///         Err(PortError::NotImplemented("toplevel_drv_path"))
///     }
/// }
/// assert!(imports::update_validated("{ ... }: { }", &[], &Refuses).is_err());
/// ```
pub fn update_validated(
    source: &str,
    remove: &[&str],
    evaluator: &dyn NixEvaluator,
) -> Result<ImportsUpdate, ImportError> {
    let up = update(source, remove)?;
    if up.changed() {
        validate::validate(&up.content, evaluator)?;
    }
    Ok(up)
}

/// Contenu de `GLF-Apps/default.nix` : liste des modules de tous les
/// panneaux compilés (chemins relatifs à `GLF-Apps/`, §4.6), dans l'ordre
/// donné, un par ligne.
///
/// ```
/// let nix = glfos_nix::imports::render_index(&["./firewall/firewall.nix", "./disks/disks.nix"]).unwrap();
/// assert!(nix.starts_with("# glfos-control-center: panel=glf-apps version=1\n"));
/// assert!(nix.ends_with("{ ... }:\n\n{\n  imports = [\n    ./firewall/firewall.nix\n    ./disks/disks.nix\n  ];\n}\n"));
/// ```
pub fn render_index(modules: &[&str]) -> Result<String, BuildError> {
    if modules.is_empty() {
        return NixFile::module(&[], AttrSet::new().with("imports", Expr::List(Vec::new())))
            .with_header(Header::index(1))
            .render();
    }
    // Vérification des chemins par le constructeur.
    for m in modules {
        Expr::path(*m).render()?;
    }
    let mut out = Header::index(1).render();
    out.push_str("{ ... }:\n\n{\n  imports = [\n");
    for m in modules {
        out.push_str("    ");
        out.push_str(m);
        out.push('\n');
    }
    out.push_str("  ];\n}\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALLER_SHAPE: &str = "{\n  lib,\n  config,\n  pkgs,\n  pkgs-unstable,\n  ...\n}:\n\nlet\n  x = 1;\nin\n{\n  environment.systemPackages = [\n    # Stable apps\n  ];\n\n  # Add your custom configuration here ↓\n}\n";

    fn ok<T>(r: Result<T, ImportError>) -> T {
        r.unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn installer_shape_gets_the_exact_lines_of_the_spec() {
        let out = ok(ensure_glf_apps(INSTALLER_SHAPE));
        let expected = INSTALLER_SHAPE.replace(
            "in\n{\n",
            &format!("in\n{{\n  {GLF_APPS_COMMENT}\n  imports = [ ./GLF-Apps ];\n\n"),
        );
        assert_eq!(out, expected);
        assert_eq!(ok(ensure_glf_apps(&out)), out);
    }

    #[test]
    fn single_line_attrset() {
        let out = ok(ensure_glf_apps("{ ... }: { a = 1; }"));
        assert_eq!(
            out,
            format!(
                "{{ ... }}: {{\n  {GLF_APPS_COMMENT}\n  imports = [ ./GLF-Apps ];\n  a = 1; }}"
            )
        );
        let empty = ok(ensure_glf_apps("{ ... }:\n{\n}\n"));
        assert_eq!(
            empty,
            format!("{{ ... }}:\n{{\n  {GLF_APPS_COMMENT}\n  imports = [ ./GLF-Apps ];\n}}\n")
        );
    }

    #[test]
    fn empty_and_inline_lists() {
        let out = ok(ensure_glf_apps("{ pkgs, ... }:\n{\n  imports = [];\n}\n"));
        assert_eq!(
            out,
            format!(
                "{{ pkgs, ... }}:\n{{\n  {GLF_APPS_COMMENT}\n  imports = [ ./GLF-Apps ];\n}}\n"
            )
        );
        let out = ok(ensure_glf_apps(
            "{ ... }:\n{\n\timports = [ ./a.nix ];\n}\n",
        ));
        assert_eq!(
            out,
            format!(
                "{{ ... }}:\n{{\n\t{GLF_APPS_COMMENT}\n\timports = [ ./GLF-Apps ./a.nix ];\n}}\n"
            )
        );
    }

    #[test]
    fn traps_in_strings_and_comments_are_ignored() {
        let src = "# imports = [ ./x.nix ];\n{lib,...}:\nlet msg = \"imports = [ ./samba.nix ]\"; in {\n\ta = msg; # ./firewall.nix\n}";
        let state = ok(inspect(src));
        assert_eq!(state.insertion, Some(Insertion::CreateAttribute));
        assert!(state.legacy.is_empty());
        let out = ok(ensure_glf_apps(src));
        assert!(out.starts_with(
            "# imports = [ ./x.nix ];\n{lib,...}:\nlet msg = \"imports = [ ./samba.nix ]\"; in {\n"
        ));
        assert!(out.contains(&format!(
            "\t{GLF_APPS_COMMENT}\n\timports = [ ./GLF-Apps ];\n\n\ta = msg;"
        )));
    }

    #[test]
    fn computed_imports_containing_glf_apps_are_accepted() {
        let src = "{ lib, ... }: { imports = [ ./GLF-Apps ] ++ lib.optional true ./b.nix; }";
        assert!(ok(has_glf_apps(src)));
        assert_eq!(ok(ensure_glf_apps(src)), src);
    }

    #[test]
    fn legacy_in_computed_imports_is_refused() {
        let src = "{ lib, ... }: { imports = [ ./firewall.nix ] ++ lib.optional true ./b.nix; }";
        assert_eq!(
            remove_imports(src, &LEGACY_IMPORTS),
            Err(ImportError::LegacyInComputedImports(
                "./firewall.nix".into()
            ))
        );
    }

    #[test]
    fn duplicated_imports_are_refused() {
        let src = "{ ... }: { imports = [ ]; imports.x = 1; }";
        assert_eq!(inspect(src), Err(ImportError::DuplicateImports));
    }

    #[test]
    fn badly_indented_legacy_lines_are_removed() {
        let src = "{ ... }:\n{\n  imports = [\n    ./firewall.nix\n./samba.nix\n./samba_setup.nix\n    ./mine.nix\n  ];\n}\n";
        let up = ok(update(src, &LEGACY_IMPORTS));
        assert_eq!(
            up.content,
            format!("{{ ... }}:\n{{\n  imports = [\n    {GLF_APPS_COMMENT}\n    ./GLF-Apps\n    ./mine.nix\n  ];\n}}\n")
        );
        assert_eq!(
            up.removed,
            ["./firewall.nix", "./samba.nix", "./samba_setup.nix"]
        );
    }

    #[test]
    fn syntax_errors_are_refused() {
        assert!(matches!(
            ensure_glf_apps("{ a = ; }"),
            Err(ImportError::Syntax(_))
        ));
    }

    #[test]
    fn empty_index() {
        let nix = render_index(&[]).unwrap_or_default();
        assert!(nix.ends_with("{ ... }:\n\n{\n  imports = [ ];\n}\n"));
        assert!(render_index(&["firewall.nix"]).is_err());
    }
}
