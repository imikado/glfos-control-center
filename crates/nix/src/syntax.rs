//! Arbre syntaxique Nix (`rnix`), pour lire sans évaluer (spec §4.5, §4.6).
//!
//! `rnix` produit un arbre **sans perte** (espaces et commentaires compris) :
//! chaque nœud connaît sa plage d'octets dans le texte source, ce qui permet
//! aux modules [`imports`](crate::imports) et [`blocks`](crate::blocks) de
//! modifier un fichier en ne touchant qu'à quelques octets.
//!
//! Ce module fournit :
//! - [`NixDocument::parse`] : analyse, refusée à la moindre erreur de syntaxe ;
//! - [`NixDocument::module_body`] : l'attrset renvoyé par un module NixOS
//!   (`{ … }:` puis, s'il existe, `let … in`) ;
//! - [`bindings`], [`lookup`], [`literal`] : lecture des attributs littéraux,
//!   pour les lecteurs de `.nix` des panneaux (migration, reprise des
//!   modifications à la main).
//!
//! Version de `rnix` : 0.15 (dernière publiée, compatible avec la chaîne Rust
//! de nixpkgs 26.11), réexportée en [`crate::rnix`].

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

use rnix::ast::{self, HasEntry, InterpolPart};
use rnix::{SyntaxKind, SyntaxNode};
/// Trait des nœuds typés (`cast`, `syntax`), que `rnix` ne réexporte pas.
pub use rowan::ast::AstNode;

use crate::text;

/// Nombre maximal de jetons consécutifs, sans séparateur, dans une même
/// expression (application de fonction ou opérateurs binaires en chaîne).
///
/// `rowan` 0.17 (sous `rnix`) recalcule le hachage de tout le sous-arbre à
/// chaque agrandissement de son cache de nœuds : une chaîne d'applications
/// (`f a b c …`) ou d'opérateurs de `n` jetons coûte donc O(n²) (4000 mots :
/// 7 s en debug). Cette borne plafonne ce coût par expression, donc rend
/// [`NixDocument::parse`] linéaire en la taille du fichier. Aucun fichier réel
/// de GLF OS n'approche cette valeur (les listes, qui n'ont pas ce défaut, ne
/// sont pas comptées).
pub const MAX_EXPRESSION_TOKENS: usize = 1000;

/// Décalage du premier jeton qui dépasse [`MAX_EXPRESSION_TOKENS`], en un seul
/// passage linéaire sur les jetons (sans construire l'arbre).
fn oversized_expression(source: &str) -> Option<usize> {
    use SyntaxKind::*;
    // Pile des délimiteurs ouverts : `true` pour un `[` (les éléments d'une
    // liste sont des expressions simples, jamais chaînées).
    let mut stack: Vec<bool> = Vec::new();
    let mut run = 0usize;
    let mut offset = 0usize;
    for (kind, text) in rnix::tokenize(source) {
        let start = offset;
        offset += text.len();
        match kind {
            TOKEN_WHITESPACE | TOKEN_COMMENT | TOKEN_STRING_CONTENT => {}
            TOKEN_L_BRACK => {
                stack.push(true);
                run = 0;
            }
            TOKEN_L_BRACE | TOKEN_L_PAREN | TOKEN_INTERPOL_START => {
                stack.push(false);
                run = 0;
            }
            TOKEN_R_BRACK | TOKEN_R_BRACE | TOKEN_R_PAREN | TOKEN_INTERPOL_END => {
                stack.pop();
                run = 0;
            }
            TOKEN_SEMICOLON | TOKEN_COMMA | TOKEN_ASSIGN | TOKEN_COLON | TOKEN_LET | TOKEN_IN
            | TOKEN_IF | TOKEN_THEN | TOKEN_ELSE | TOKEN_WITH | TOKEN_ASSERT | TOKEN_INHERIT => {
                run = 0
            }
            _ => {
                if stack.last() != Some(&true) {
                    run += 1;
                    if run > MAX_EXPRESSION_TOKENS {
                        return Some(start);
                    }
                }
            }
        }
    }
    None
}

/// Erreur de syntaxe Nix, avec sa position (ligne et colonne à partir de 1).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Nix syntax error at line {line}, column {column}: {message}")]
pub struct SyntaxError {
    /// Ligne (à partir de 1).
    pub line: usize,
    /// Colonne en caractères (à partir de 1).
    pub column: usize,
    /// Message du parseur.
    pub message: String,
}

/// Le corps d'un module n'est pas un attrset que l'on sait modifier.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BodyError {
    /// Fichier vide (aucune expression).
    #[error("the file contains no expression")]
    Empty,
    /// Le module renvoie autre chose qu'un attrset littéral (`lib.mkMerge`,
    /// `if`, appel de fonction…).
    #[error("the module does not return a literal attribute set (found `{found}`)")]
    NotAttrSet {
        /// Début de l'expression trouvée (au plus 60 caractères).
        found: String,
    },
}

/// Fichier Nix analysé, sans erreur de syntaxe.
///
/// ```
/// use glfos_nix::NixDocument;
///
/// let doc = NixDocument::parse("{ pkgs, ... }:\nlet x = 1; in\n{ a.b = x; }\n").unwrap();
/// let body = doc.module_body().unwrap();
/// assert_eq!(glfos_nix::syntax::bindings(&body)[0].path, ["a", "b"]);
/// assert!(NixDocument::parse("{ a = ; }").is_err());
/// ```
#[derive(Clone)]
pub struct NixDocument {
    source: String,
    root: ast::Root,
}

impl fmt::Debug for NixDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NixDocument")
            .field("len", &self.source.len())
            .finish()
    }
}

impl NixDocument {
    /// Analyse `source`. Échoue à la première erreur de syntaxe : on ne lit
    /// ni ne modifie jamais un fichier mal formé.
    pub fn parse(source: &str) -> Result<Self, SyntaxError> {
        if let Some(offset) = oversized_expression(source) {
            let (line, column) = text::line_col(source, offset);
            return Err(SyntaxError {
                line,
                column,
                message: format!(
                    "expression too long (more than {MAX_EXPRESSION_TOKENS} consecutive tokens \
                     without separator)"
                ),
            });
        }
        let parse = ast::Root::parse(source);
        if let Some(error) = parse.errors().first() {
            let offset = error_offset(error).unwrap_or(source.len());
            let (line, column) = text::line_col(source, offset);
            return Err(SyntaxError {
                line,
                column,
                message: error.to_string(),
            });
        }
        Ok(NixDocument {
            source: source.to_owned(),
            root: parse.tree(),
        })
    }

    /// Texte source, inchangé.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Racine de l'arbre `rnix`.
    pub fn root(&self) -> &ast::Root {
        &self.root
    }

    /// Expression principale du fichier.
    pub fn expr(&self) -> Option<ast::Expr> {
        self.root.expr()
    }

    /// Attrset renvoyé par le module : traverse la fonction de module
    /// (`{ lib, pkgs, ... }:`), les parenthèses, `let … in` et `with …;`.
    ///
    /// ```
    /// use glfos_nix::NixDocument;
    /// use glfos_nix::syntax::AstNode as _;
    ///
    /// let doc = NixDocument::parse("{ lib, ... }:\nlet a = 1;\nin\n{ x = a; }\n").unwrap();
    /// let body = doc.module_body().unwrap();
    /// assert_eq!(glfos_nix::syntax::text_of(doc.source(), body.syntax()), "{ x = a; }");
    ///
    /// let merged = NixDocument::parse("{ lib, ... }: lib.mkMerge [ { } ]").unwrap();
    /// assert!(merged.module_body().is_err());
    /// ```
    pub fn module_body(&self) -> Result<ast::AttrSet, BodyError> {
        let mut expr = self.expr().ok_or(BodyError::Empty)?;
        let mut seen_lambda = false;
        loop {
            expr = match expr {
                ast::Expr::AttrSet(set) => return Ok(set),
                ast::Expr::Lambda(lambda) if !seen_lambda => {
                    seen_lambda = true;
                    lambda.body().ok_or(BodyError::Empty)?
                }
                ast::Expr::Paren(p) => p.expr().ok_or(BodyError::Empty)?,
                ast::Expr::LetIn(l) => l.body().ok_or(BodyError::Empty)?,
                ast::Expr::With(w) => w.body().ok_or(BodyError::Empty)?,
                other => {
                    let found: String = other
                        .syntax()
                        .to_string()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(60)
                        .collect();
                    return Err(BodyError::NotAttrSet { found });
                }
            };
        }
    }
}

fn error_offset(error: &rnix::ParseError) -> Option<usize> {
    use rnix::ParseError as E;
    let range = match error {
        E::Unexpected(r)
        | E::UnexpectedExtra(r)
        | E::UnexpectedWanted(_, r, _)
        | E::UnexpectedDoubleBind(r)
        | E::DuplicatedArgs(r, _) => *r,
        _ => return None,
    };
    Some(usize::from(range.start()))
}

/// Plage d'octets d'un nœud dans le texte source.
pub fn byte_range(node: &SyntaxNode) -> Range<usize> {
    let r = node.text_range();
    usize::from(r.start())..usize::from(r.end())
}

/// Texte source d'un nœud.
///
/// ```
/// use glfos_nix::NixDocument;
/// use glfos_nix::syntax::{bindings, text_of};
/// use glfos_nix::syntax::AstNode as _;
///
/// let doc = NixDocument::parse("{ a = [ 1 2 ]; }").unwrap();
/// let first = bindings(&doc.module_body().unwrap()).remove(0);
/// assert_eq!(text_of(doc.source(), first.value.syntax()), "[ 1 2 ]");
/// ```
pub fn text_of<'a>(source: &'a str, node: &SyntaxNode) -> &'a str {
    &source[byte_range(node)]
}

/// Attribution `chemin = valeur;` d'un attrset, chemin aplati.
#[derive(Debug, Clone)]
pub struct Binding {
    /// Composants du chemin, clés entre guillemets décodées
    /// (`fileSystems."/data".device` → `["fileSystems", "/data", "device"]`).
    /// Une clé dynamique (`${…}`) garde son texte source.
    pub path: Vec<String>,
    /// Vrai si un composant est dynamique (`${…}`, chaîne interpolée).
    pub dynamic: bool,
    /// Valeur.
    pub value: ast::Expr,
    /// Attributions imbriquées qui mènent à la valeur, de la plus extérieure
    /// (enfant direct de l'attrset lu) à la plus intérieure.
    pub entries: Vec<ast::AttrpathValue>,
}

impl Binding {
    /// Vrai si le chemin commence par `prefix`.
    pub fn starts_with(&self, prefix: &[&str]) -> bool {
        !self.dynamic
            && self.path.len() >= prefix.len()
            && self.path.iter().zip(prefix).all(|(a, b)| a == b)
    }

    /// Vrai si le chemin vaut exactement `path`.
    pub fn is(&self, path: &[&str]) -> bool {
        self.path.len() == path.len() && self.starts_with(path)
    }
}

/// Clé d'un attribut : identifiant, ou chaîne sans interpolation. `None` pour
/// une clé dynamique.
pub fn attr_key(attr: &ast::Attr) -> Option<String> {
    match attr {
        ast::Attr::Ident(i) => Some(i.syntax().text().to_string()),
        ast::Attr::Str(s) => string_value(s),
        ast::Attr::Dynamic(d) => match d.expr()? {
            ast::Expr::Str(s) => string_value(&s),
            _ => None,
        },
    }
}

/// Valeur d'une chaîne sans interpolation (échappements décodés).
pub fn string_value(s: &ast::Str) -> Option<String> {
    let mut out = String::new();
    for part in s.normalized_parts() {
        match part {
            InterpolPart::Literal(l) => out.push_str(&l),
            InterpolPart::Interpolation(_) => return None,
        }
    }
    Some(out)
}

fn attrpath_keys(path: &ast::Attrpath) -> (Vec<String>, bool) {
    let mut dynamic = false;
    let keys = path
        .attrs()
        .map(|a| {
            attr_key(&a).unwrap_or_else(|| {
                dynamic = true;
                a.syntax().text().to_string()
            })
        })
        .collect();
    (keys, dynamic)
}

/// Toutes les attributions d'un attrset, chemins aplatis : les attrsets
/// imbriqués sont parcourus, `a = { b = 1; };` donne `["a", "b"]` comme
/// `a.b = 1;`. Un attrset vide, `rec` ou qui contient un `inherit` reste une
/// valeur feuille. Les `inherit` de l'attrset lu sont ignorés.
///
/// ```
/// use glfos_nix::NixDocument;
/// use glfos_nix::syntax::bindings;
///
/// let doc = NixDocument::parse(r#"{ networking.firewall = { enable = true; }; x."a b" = 1; }"#).unwrap();
/// let paths: Vec<_> = bindings(&doc.module_body().unwrap()).into_iter().map(|b| b.path).collect();
/// assert_eq!(paths, [vec!["networking", "firewall", "enable"], vec!["x", "a b"]]);
/// ```
pub fn bindings(set: &ast::AttrSet) -> Vec<Binding> {
    let mut out = Vec::new();
    collect(set, &[], false, &[], &mut out);
    out
}

fn collect(
    set: &ast::AttrSet,
    prefix: &[String],
    prefix_dynamic: bool,
    chain: &[ast::AttrpathValue],
    out: &mut Vec<Binding>,
) {
    for entry in set.attrpath_values() {
        let (Some(attrpath), Some(value)) = (entry.attrpath(), entry.value()) else {
            continue;
        };
        let (keys, dynamic) = attrpath_keys(&attrpath);
        let mut path = prefix.to_vec();
        path.extend(keys);
        let dynamic = dynamic || prefix_dynamic;
        let mut entries = chain.to_vec();
        entries.push(entry.clone());
        match &value {
            // Un attrset vide, `rec` ou avec `inherit` reste une feuille : ses
            // attributions ne se résument pas à des chemins.
            ast::Expr::AttrSet(inner)
                if inner.rec_token().is_none()
                    && inner.inherits().next().is_none()
                    && inner.attrpath_values().next().is_some() =>
            {
                collect(inner, &path, dynamic, &entries, out);
            }
            _ => out.push(Binding {
                path,
                dynamic,
                value,
                entries,
            }),
        }
    }
}

/// Attributions directes d'un attrset (sans descendre dans les valeurs).
pub fn direct_bindings(set: &ast::AttrSet) -> Vec<Binding> {
    set.attrpath_values()
        .filter_map(|entry| {
            let (keys, dynamic) = attrpath_keys(&entry.attrpath()?);
            Some(Binding {
                path: keys,
                dynamic,
                value: entry.value()?,
                entries: vec![entry],
            })
        })
        .collect()
}

/// Valeur d'un attribut par son chemin complet, quelle que soit la forme
/// d'écriture (pointée ou imbriquée). Un attrset dont toutes les
/// attributions sont sous `path` est reconstruit en [`Literal::AttrSet`] par
/// [`lookup_literal`] ; ici, seule une valeur feuille est renvoyée.
///
/// ```
/// use glfos_nix::NixDocument;
/// use glfos_nix::syntax::{lookup, literal};
/// use glfos_nix::Literal;
///
/// let doc = NixDocument::parse("{ services.openssh = { enable = true; }; }").unwrap();
/// let v = lookup(&doc.module_body().unwrap(), &["services", "openssh", "enable"]).unwrap();
/// assert_eq!(literal(&v), Some(Literal::Bool(true)));
/// ```
pub fn lookup(set: &ast::AttrSet, path: &[&str]) -> Option<ast::Expr> {
    bindings(set)
        .into_iter()
        .find(|b| b.is(path))
        .map(|b| b.value)
}

/// Valeur littérale sous `path` : une feuille, ou l'attrset formé par toutes
/// les attributions qui commencent par `path`. `None` si rien n'est défini
/// ou si une valeur n'est pas littérale.
///
/// ```
/// use glfos_nix::NixDocument;
/// use glfos_nix::syntax::lookup_literal;
///
/// let doc = NixDocument::parse(r#"{ fileSystems."/d".device = "/dev/x"; fileSystems."/d".fsType = "ext4"; }"#).unwrap();
/// let fs = lookup_literal(&doc.module_body().unwrap(), &["fileSystems", "/d"]).unwrap();
/// assert_eq!(fs.get("fsType").and_then(|v| v.as_str()), Some("ext4"));
/// ```
pub fn lookup_literal(set: &ast::AttrSet, path: &[&str]) -> Option<Literal> {
    let found: Vec<Binding> = bindings(set)
        .into_iter()
        .filter(|b| b.starts_with(path))
        .collect();
    if found.is_empty() {
        return None;
    }
    if let [single] = found.as_slice() {
        if single.path.len() == path.len() {
            return literal(&single.value);
        }
    }
    let mut map = BTreeMap::new();
    for b in &found {
        if b.path.len() == path.len() {
            return None;
        }
        insert_literal(&mut map, &b.path[path.len()..], literal(&b.value)?)?;
    }
    Some(Literal::AttrSet(map))
}

fn insert_literal(
    map: &mut BTreeMap<String, Literal>,
    path: &[String],
    value: Literal,
) -> Option<()> {
    let (first, rest) = path.split_first()?;
    if rest.is_empty() {
        if map.contains_key(first) {
            return None;
        }
        map.insert(first.clone(), value);
        return Some(());
    }
    let entry = map
        .entry(first.clone())
        .or_insert_with(|| Literal::AttrSet(BTreeMap::new()));
    match entry {
        Literal::AttrSet(inner) => insert_literal(inner, rest, value),
        _ => None,
    }
}

/// Valeur Nix littérale, lue sans évaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// Entier.
    Int(i64),
    /// Flottant.
    Float(f64),
    /// Chaîne sans interpolation, échappements décodés.
    String(String),
    /// Chemin sans interpolation, texte tel qu'écrit (`./a.nix`, `/etc/x`).
    Path(String),
    /// Liste de littéraux.
    List(Vec<Literal>),
    /// Attrset de littéraux (chemins pointés dépliés).
    AttrSet(BTreeMap<String, Literal>),
}

impl Literal {
    /// La chaîne, si c'en est une.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Literal::String(s) => Some(s),
            _ => None,
        }
    }

    /// Le booléen, si c'en est un.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Literal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// L'entier, si c'en est un.
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Literal::Int(i) => Some(*i),
            _ => None,
        }
    }

    /// Les éléments, si c'est une liste.
    pub fn as_list(&self) -> Option<&[Literal]> {
        match self {
            Literal::List(l) => Some(l),
            _ => None,
        }
    }

    /// Une liste de chaînes (`[ "a" "b" ]`), sinon `None`.
    pub fn as_string_list(&self) -> Option<Vec<String>> {
        self.as_list()?
            .iter()
            .map(|l| l.as_str().map(str::to_owned))
            .collect()
    }

    /// Un attribut, si c'est un attrset.
    pub fn get(&self, key: &str) -> Option<&Literal> {
        match self {
            Literal::AttrSet(m) => m.get(key),
            _ => None,
        }
    }
}

/// Lit une expression littérale (`null`, booléens, nombres, chaînes et
/// chemins sans interpolation, listes et attrsets de littéraux). `None` pour
/// toute expression à évaluer (variable, appel, `${…}`, `rec`, `inherit`…).
///
/// ```
/// use glfos_nix::NixDocument;
/// use glfos_nix::syntax::literal;
/// use glfos_nix::Literal;
///
/// let doc = NixDocument::parse(r#"[ 22 (-1) "a\"b" ./x.nix true null ]"#).unwrap();
/// let lit = literal(&doc.expr().unwrap()).unwrap();
/// assert_eq!(lit, Literal::List(vec![
///     Literal::Int(22), Literal::Int(-1), Literal::String("a\"b".into()),
///     Literal::Path("./x.nix".into()), Literal::Bool(true), Literal::Null,
/// ]));
/// let doc = NixDocument::parse("[ pkgs.htop ]").unwrap();
/// assert_eq!(literal(&doc.expr().unwrap()), None);
/// ```
pub fn literal(expr: &ast::Expr) -> Option<Literal> {
    match expr {
        ast::Expr::Ident(i) => match i.syntax().text().to_string().as_str() {
            "true" => Some(Literal::Bool(true)),
            "false" => Some(Literal::Bool(false)),
            "null" => Some(Literal::Null),
            _ => None,
        },
        ast::Expr::Literal(l) => match l.kind() {
            ast::LiteralKind::Integer(i) => i.value().ok().map(Literal::Int),
            ast::LiteralKind::Float(f) => f.value().ok().map(Literal::Float),
            ast::LiteralKind::Uri(u) => Some(Literal::String(
                rnix::ast::AstToken::syntax(&u).text().to_string(),
            )),
        },
        ast::Expr::Str(s) => string_value(s).map(Literal::String),
        ast::Expr::PathAbs(_) | ast::Expr::PathRel(_) | ast::Expr::PathHome(_) => {
            path_text(expr.syntax()).map(Literal::Path)
        }
        ast::Expr::Paren(p) => literal(&p.expr()?),
        ast::Expr::UnaryOp(u) if u.operator() == Some(ast::UnaryOpKind::Negate) => {
            match literal(&u.expr()?)? {
                Literal::Int(i) => i.checked_neg().map(Literal::Int),
                Literal::Float(f) => Some(Literal::Float(-f)),
                _ => None,
            }
        }
        ast::Expr::List(l) => l
            .items()
            .map(|i| literal(&i))
            .collect::<Option<_>>()
            .map(Literal::List),
        ast::Expr::AttrSet(set) => {
            if set.rec_token().is_some() || set.inherits().next().is_some() {
                return None;
            }
            let mut map = BTreeMap::new();
            for b in bindings(set) {
                if b.dynamic {
                    return None;
                }
                insert_literal(&mut map, &b.path, literal(&b.value)?)?;
            }
            Some(Literal::AttrSet(map))
        }
        _ => None,
    }
}

/// Texte d'un chemin sans interpolation (`./GLF-Apps`), sinon `None`.
pub fn path_text(node: &SyntaxNode) -> Option<String> {
    if !matches!(
        node.kind(),
        SyntaxKind::NODE_PATH_ABS | SyntaxKind::NODE_PATH_REL | SyntaxKind::NODE_PATH_HOME
    ) {
        return None;
    }
    if node.children().next().is_some() {
        return None; // interpolation
    }
    Some(node.text().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(src: &str) -> ast::AttrSet {
        NixDocument::parse(src)
            .and_then(|d| {
                d.module_body().map_err(|e| SyntaxError {
                    line: 0,
                    column: 0,
                    message: e.to_string(),
                })
            })
            .unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn syntax_error_has_a_position() {
        let err = NixDocument::parse("{\n  a = ;\n}").unwrap_err();
        assert_eq!(err.line, 2);
    }

    #[test]
    fn module_body_through_let_and_with() {
        let b = body("{ pkgs, ... }:\nwith pkgs;\nlet a = 1; in let b = 2; in\n{ x = 1; }");
        assert_eq!(bindings(&b)[0].path, ["x"]);
    }

    #[test]
    fn module_body_refuses_other_shapes() {
        for src in [
            "{ lib, ... }: lib.mkMerge [ { } ]",
            "{ config, ... }: if true then { } else { }",
            "x: y: { }",
        ] {
            let doc = NixDocument::parse(src).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                matches!(doc.module_body(), Err(BodyError::NotAttrSet { .. })),
                "{src}"
            );
        }
        // Fichier vide : erreur de syntaxe ou corps vide, jamais un attrset.
        assert!(NixDocument::parse("").map_or(true, |d| d.module_body() == Err(BodyError::Empty)));
    }

    #[test]
    fn literal_attrsets_merge_dotted_and_nested() {
        let b = body(r#"{ a.b = 1; a = { c = "x"; }; }"#);
        let lit = lookup_literal(&b, &["a"]).unwrap_or(Literal::Null);
        assert_eq!(lit.get("b"), Some(&Literal::Int(1)));
        assert_eq!(lit.get("c").and_then(Literal::as_str), Some("x"));
        assert_eq!(lookup_literal(&b, &["z"]), None);
    }

    #[test]
    fn non_literals_are_refused() {
        let b = body(r#"{ a = "${x}"; b = rec { c = 1; }; d = [ "a" "b" ]; }"#);
        assert_eq!(lookup_literal(&b, &["a"]), None);
        assert_eq!(lookup(&b, &["b"]).and_then(|e| literal(&e)), None);
        assert_eq!(
            lookup_literal(&b, &["d"]).and_then(|l| l.as_string_list()),
            Some(vec!["a".to_owned(), "b".to_owned()])
        );
    }

    #[test]
    fn dynamic_keys_are_flagged() {
        let b = body(r#"{ ${name} = 1; "lit${x}" = 2; }"#);
        assert!(bindings(&b).iter().all(|b| b.dynamic));
    }
}

#[cfg(test)]
mod perf_tests {
    use super::*;

    /// REQ-IMPL-10-001 : une chaîne d'applications est bornée (déterministe,
    /// sans mesure de temps), à la limite exacte.
    #[test]
    fn expression_chain_is_bounded() {
        let ok = format!("{{ a = f{}; }}", " x".repeat(MAX_EXPRESSION_TOKENS - 2));
        assert!(NixDocument::parse(&ok).is_ok());
        let too_long = format!("{{ a = f{}; }}", " x".repeat(MAX_EXPRESSION_TOKENS + 1));
        let err = NixDocument::parse(&too_long).unwrap_err();
        assert_eq!(err.line, 1);
        assert!(err.message.contains("expression too long"), "{err}");
        let ops = format!("{{ a = 1{}; }}", " + 1".repeat(MAX_EXPRESSION_TOKENS));
        assert!(NixDocument::parse(&ops).is_err());
    }

    /// Les listes, les attrsets et les séparateurs remettent le compteur à zéro.
    #[test]
    fn long_lists_and_many_bindings_are_accepted() {
        let list = format!(
            "{{ a = [{} ]; }}",
            " word".repeat(10 * MAX_EXPRESSION_TOKENS)
        );
        assert!(NixDocument::parse(&list).is_ok());
        let sets = "{ a = f x y; b = g z; }\n";
        assert!(NixDocument::parse(sets).is_ok());
    }

    /// Fichier de plusieurs Mio : l'analyse reste linéaire. Marge très large
    /// (plusieurs dizaines de fois le temps mesuré) pour ne pas être instable.
    #[test]
    fn multi_megabyte_file_parses_in_bounded_time() {
        let mut src = String::from("{ pkgs, ... }:\n{\n");
        let mut i = 0;
        while src.len() < 3 * 1024 * 1024 {
            src.push_str(&format!("  services.s{i}.opt = \"{}\";\n", "x".repeat(100)));
            i += 1;
        }
        src.push_str("}\n");
        let start = std::time::Instant::now();
        let doc = NixDocument::parse(&src).unwrap();
        let elapsed = start.elapsed();
        assert_eq!(doc.source().len(), src.len());
        assert!(
            elapsed < std::time::Duration::from_secs(120),
            "analyse trop lente : {elapsed:?}"
        );
    }

    /// Pire cas accepté : une chaîne à la limite, répétée sur tout le fichier,
    /// coûte `fichier / borne` fois le coût d'une chaîne, donc reste linéaire.
    #[test]
    fn repeated_max_chains_stay_linear() {
        let chain = format!("f{}", " x".repeat(MAX_EXPRESSION_TOKENS - 2));
        let mut src = String::from("{\n");
        for i in 0..40 {
            src.push_str(&format!("  a{i} = {chain};\n"));
        }
        src.push_str("}\n");
        let start = std::time::Instant::now();
        assert!(NixDocument::parse(&src).is_ok());
        assert!(start.elapsed() < std::time::Duration::from_secs(60));
    }
}
