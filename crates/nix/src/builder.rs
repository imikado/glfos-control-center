//! Constructeur typé d'expressions Nix (spec §4.5, « Génération »).
//!
//! - **Aucune concaténation** de valeurs saisies : les chaînes sont échappées
//!   (`\`, `"`, `${`, fins de ligne), les chemins, identifiants et clés sont
//!   vérifiés.
//! - **Sortie déterministe** : les clés d'un attrset sont triées
//!   (`BTreeMap`), l'indentation est fixe (deux espaces). Même entrée, même
//!   fichier, octet pour octet.
//! - **Lisible** : un attrset qui n'a qu'un attribut est écrit en notation
//!   pointée (`networking.firewall.enable = true;`), une courte liste de
//!   valeurs simples tient sur une ligne.
//! - Passage par `nixfmt` si le port [`NixFormatter`] est disponible
//!   ([`NixFile::render_with`]).
//!
//! Les constructeurs sont infaillibles ; les valeurs invalides (chemin mal
//! formé, identifiant invalide, octet nul) sont signalées par
//! [`NixFile::render`] / [`Expr::render`] ([`BuildError`]).
//!
//! ```
//! use glfos_nix::{AttrSet, Expr, Header, NixFile};
//!
//! let body = AttrSet::new()
//!     .with_path(&["networking", "firewall", "enable"], true)
//!     .with_path(&["networking", "firewall", "allowedTCPPorts"], Expr::list([22, 80]))
//!     .with_path(&["services", "openssh", "enable"], Expr::mk_force(false));
//! let file = NixFile::module(&["lib"], body).with_header(Header::new("firewall", 1));
//! let nix = file.render().unwrap();
//! assert!(nix.starts_with("# glfos-control-center: panel=firewall version=1\n"));
//! assert!(nix.ends_with(
//!     "{ lib, ... }:\n\n{\n  networking.firewall = {\n    allowedTCPPorts = [ 22 80 ];\n    enable = true;\n  };\n  services.openssh.enable = lib.mkForce false;\n}\n"
//! ));
//! ```

use std::collections::BTreeMap;

use glfos_core::contract::NixFormatter;

use crate::header::Header;

/// Largeur maximale d'une liste écrite sur une seule ligne.
const MAX_INLINE_WIDTH: usize = 80;

/// Mots-clés Nix : jamais utilisés comme identifiant nu.
const KEYWORDS: &[&str] = &[
    "assert", "else", "if", "in", "inherit", "let", "or", "rec", "then", "with",
];

/// Valeur impossible à écrire en Nix.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    /// Chaîne contenant un octet nul (impossible en Nix).
    #[error("string contains a NUL character")]
    NulInString,
    /// Chemin mal formé (attendu : `./a/b`, `../a`, `/a/b`, caractères
    /// `A-Za-z0-9._+-`).
    #[error("invalid Nix path {0:?}")]
    InvalidPath(String),
    /// Identifiant ou chemin de variable invalide (`pkgs.htop`, `lib.mkForce`).
    #[error("invalid Nix identifier {0:?}")]
    InvalidIdentifier(String),
    /// Nom d'argument de module invalide.
    #[error("invalid module argument {0:?}")]
    InvalidArgument(String),
}

/// Expression Nix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// Entier (les négatifs sont parenthésés dans une liste ou un appel).
    Int(i64),
    /// Chaîne `"…"`, échappée à l'écriture.
    Str(String),
    /// Chaîne sur plusieurs lignes `''…''`, échappée à l'écriture.
    Multiline(String),
    /// Chemin (`./GLF-Apps`, `/etc/x`), vérifié à l'écriture.
    Path(String),
    /// Variable ou sélection (`pkgs.htop`, `config.services.x.enable`),
    /// vérifiée à l'écriture.
    Var(String),
    /// Liste.
    List(Vec<Expr>),
    /// Attrset.
    Attrs(AttrSet),
    /// Application `f a b` (arguments parenthésés si besoin).
    Apply(Box<Expr>, Vec<Expr>),
}

impl Expr {
    /// Chaîne Nix (échappée à l'écriture).
    ///
    /// ```
    /// use glfos_nix::Expr;
    /// assert_eq!(Expr::string("a \"b\" ${c}\n").render().unwrap(), r#""a \"b\" \${c}\n""#);
    /// ```
    pub fn string(value: impl Into<String>) -> Self {
        Expr::Str(value.into())
    }

    /// Chaîne sur plusieurs lignes (`''…''`), pour les scripts et fichiers
    /// texte. `''` et `${` y sont échappés.
    ///
    /// ```
    /// use glfos_nix::Expr;
    /// assert_eq!(Expr::multiline("a ${b}\n").render().unwrap(), "''\n  a ''${b}\n''");
    /// ```
    pub fn multiline(value: impl Into<String>) -> Self {
        Expr::Multiline(value.into())
    }

    /// Chemin Nix.
    ///
    /// ```
    /// use glfos_nix::Expr;
    /// assert_eq!(Expr::path("./GLF-Apps").render().unwrap(), "./GLF-Apps");
    /// assert!(Expr::path("./a b").render().is_err());
    /// ```
    pub fn path(value: impl Into<String>) -> Self {
        Expr::Path(value.into())
    }

    /// Variable ou sélection pointée (`pkgs.htop`).
    ///
    /// ```
    /// use glfos_nix::Expr;
    /// assert_eq!(Expr::var("pkgs.cifs-utils").render().unwrap(), "pkgs.cifs-utils");
    /// assert!(Expr::var("pkgs.${x}").render().is_err());
    /// ```
    pub fn var(value: impl Into<String>) -> Self {
        Expr::Var(value.into())
    }

    /// Liste.
    ///
    /// ```
    /// use glfos_nix::Expr;
    /// assert_eq!(Expr::list(["a", "b"]).render().unwrap(), r#"[ "a" "b" ]"#);
    /// assert_eq!(Expr::list(Vec::<Expr>::new()).render().unwrap(), "[ ]");
    /// ```
    pub fn list<T: Into<Expr>>(items: impl IntoIterator<Item = T>) -> Self {
        Expr::List(items.into_iter().map(Into::into).collect())
    }

    /// Application d'une fonction.
    ///
    /// ```
    /// use glfos_nix::Expr;
    /// let e = Expr::apply(Expr::var("lib.mkDefault"), [Expr::Int(-1)]);
    /// assert_eq!(e.render().unwrap(), "lib.mkDefault (-1)");
    /// ```
    pub fn apply(function: Expr, args: impl IntoIterator<Item = Expr>) -> Self {
        Expr::Apply(Box::new(function), args.into_iter().collect())
    }

    /// `lib.mkForce <value>`.
    ///
    /// ```
    /// use glfos_nix::Expr;
    /// assert_eq!(Expr::mk_force(false).render().unwrap(), "lib.mkForce false");
    /// ```
    pub fn mk_force(value: impl Into<Expr>) -> Self {
        Expr::apply(Expr::var("lib.mkForce"), [value.into()])
    }

    /// `lib.mkDefault <value>`.
    ///
    /// ```
    /// use glfos_nix::Expr;
    /// assert_eq!(Expr::mk_default(1).render().unwrap(), "lib.mkDefault 1");
    /// ```
    pub fn mk_default(value: impl Into<Expr>) -> Self {
        Expr::apply(Expr::var("lib.mkDefault"), [value.into()])
    }

    /// `lib.mkIf <condition> <value>`.
    ///
    /// ```
    /// use glfos_nix::{AttrSet, Expr};
    /// let e = Expr::mk_if(Expr::var("config.services.samba.enable"), AttrSet::new().with("a", 1));
    /// assert_eq!(e.render().unwrap(), "lib.mkIf config.services.samba.enable {\n  a = 1;\n}");
    /// ```
    pub fn mk_if(condition: impl Into<Expr>, value: impl Into<Expr>) -> Self {
        Expr::apply(Expr::var("lib.mkIf"), [condition.into(), value.into()])
    }

    /// Écrit l'expression seule (indentation à partir de 0).
    pub fn render(&self) -> Result<String, BuildError> {
        let mut out = String::new();
        write_expr(&mut out, self, 0, false)?;
        Ok(out)
    }
}

impl From<bool> for Expr {
    fn from(v: bool) -> Self {
        Expr::Bool(v)
    }
}

impl From<i64> for Expr {
    fn from(v: i64) -> Self {
        Expr::Int(v)
    }
}

impl From<i32> for Expr {
    fn from(v: i32) -> Self {
        Expr::Int(i64::from(v))
    }
}

impl From<u16> for Expr {
    fn from(v: u16) -> Self {
        Expr::Int(i64::from(v))
    }
}

impl From<u32> for Expr {
    fn from(v: u32) -> Self {
        Expr::Int(i64::from(v))
    }
}

impl From<&str> for Expr {
    fn from(v: &str) -> Self {
        Expr::Str(v.to_owned())
    }
}

impl From<String> for Expr {
    fn from(v: String) -> Self {
        Expr::Str(v)
    }
}

impl From<&String> for Expr {
    fn from(v: &String) -> Self {
        Expr::Str(v.clone())
    }
}

impl From<AttrSet> for Expr {
    fn from(v: AttrSet) -> Self {
        Expr::Attrs(v)
    }
}

impl From<Vec<Expr>> for Expr {
    fn from(v: Vec<Expr>) -> Self {
        Expr::List(v)
    }
}

/// Attribut d'un [`AttrSet`] : valeur et commentaire facultatif.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    value: Expr,
    comment: Option<String>,
}

/// Attrset aux clés triées (sortie déterministe).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttrSet {
    entries: BTreeMap<String, Entry>,
}

impl AttrSet {
    /// Attrset vide.
    pub fn new() -> Self {
        AttrSet::default()
    }

    /// Ajoute (ou remplace) l'attribut `key`. La clé est une clé simple : elle
    /// est écrite entre guillemets si ce n'est pas un identifiant
    /// (`"/media/data"`).
    ///
    /// ```
    /// use glfos_nix::AttrSet;
    /// let mut set = AttrSet::new();
    /// set.insert("/media/data", 1).insert("b", 2);
    /// assert_eq!(glfos_nix::Expr::from(set).render().unwrap(), "{\n  \"/media/data\" = 1;\n  b = 2;\n}");
    /// ```
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<Expr>) -> &mut Self {
        self.entries.insert(
            key.into(),
            Entry {
                value: value.into(),
                comment: None,
            },
        );
        self
    }

    /// Comme [`insert`](Self::insert), en chaîne.
    pub fn with(mut self, key: impl Into<String>, value: impl Into<Expr>) -> Self {
        self.insert(key, value);
        self
    }

    /// Ajoute une valeur sous un chemin (`["services", "samba", "enable"]`),
    /// en créant ou en complétant les attrsets intermédiaires. Une valeur non
    /// attrset déjà présente sur le chemin est remplacée.
    ///
    /// ```
    /// use glfos_nix::{AttrSet, Expr};
    /// let set = AttrSet::new()
    ///     .with_path(&["services", "samba", "enable"], true)
    ///     .with_path(&["services", "samba", "openFirewall"], true);
    /// assert_eq!(Expr::from(set).render().unwrap(),
    ///     "{\n  services.samba = {\n    enable = true;\n    openFirewall = true;\n  };\n}");
    /// ```
    pub fn insert_path(&mut self, path: &[&str], value: impl Into<Expr>) -> &mut Self {
        match path {
            [] => {}
            [key] => {
                self.insert(*key, value);
            }
            [key, rest @ ..] => {
                let entry = self
                    .entries
                    .entry((*key).to_owned())
                    .or_insert_with(|| Entry {
                        value: Expr::Attrs(AttrSet::new()),
                        comment: None,
                    });
                if !matches!(entry.value, Expr::Attrs(_)) {
                    entry.value = Expr::Attrs(AttrSet::new());
                }
                if let Expr::Attrs(inner) = &mut entry.value {
                    inner.insert_path(rest, value);
                }
            }
        }
        self
    }

    /// Comme [`insert_path`](Self::insert_path), en chaîne.
    pub fn with_path(mut self, path: &[&str], value: impl Into<Expr>) -> Self {
        self.insert_path(path, value);
        self
    }

    /// Commentaire écrit au-dessus de l'attribut `key` (déjà inséré). Une
    /// ligne de commentaire par ligne de `text`.
    ///
    /// ```
    /// use glfos_nix::{AttrSet, Expr};
    /// let mut set = AttrSet::new().with("a", 1);
    /// set.comment("a", "Port SSH");
    /// assert_eq!(Expr::from(set).render().unwrap(), "{\n  # Port SSH\n  a = 1;\n}");
    /// ```
    pub fn comment(&mut self, key: &str, text: impl Into<String>) -> &mut Self {
        if let Some(entry) = self.entries.get_mut(key) {
            entry.comment = Some(text.into());
        }
        self
    }

    /// Nombre d'attributs directs.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Vrai si l'attrset est vide.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Valeur de l'attribut direct `key`.
    pub fn get(&self, key: &str) -> Option<&Expr> {
        self.entries.get(key).map(|e| &e.value)
    }
}

/// Fichier `.nix` généré : en-tête, fonction de module, corps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixFile {
    header: Option<Header>,
    args: Option<Vec<String>>,
    body: Expr,
}

impl NixFile {
    /// Module NixOS : `{ <args>, ... }:` puis le corps. Les modules de
    /// `GLF-Apps/` s'en tiennent à `config`, `lib`, `pkgs` sauf besoin réel
    /// (§4.5).
    ///
    /// ```
    /// use glfos_nix::{AttrSet, NixFile};
    /// let nix = NixFile::module(&[], AttrSet::new()).render().unwrap();
    /// assert_eq!(nix, "{ ... }:\n\n{ }\n");
    /// ```
    pub fn module(args: &[&str], body: AttrSet) -> Self {
        NixFile {
            header: None,
            args: Some(args.iter().map(|a| (*a).to_owned()).collect()),
            body: Expr::Attrs(body),
        }
    }

    /// Fichier qui n'est qu'une expression (pas de fonction de module).
    ///
    /// ```
    /// use glfos_nix::{Expr, NixFile};
    /// assert_eq!(NixFile::expression(Expr::list([1])).render().unwrap(), "[ 1 ]\n");
    /// ```
    pub fn expression(body: Expr) -> Self {
        NixFile {
            header: None,
            args: None,
            body,
        }
    }

    /// Ajoute l'en-tête des fichiers générés ([`Header`]).
    pub fn with_header(mut self, header: Header) -> Self {
        self.header = Some(header);
        self
    }

    /// Écrit le fichier avec l'indentation du constructeur (déterministe,
    /// fin de ligne finale).
    pub fn render(&self) -> Result<String, BuildError> {
        let mut out = String::new();
        if let Some(header) = &self.header {
            out.push_str(&header.render());
        }
        if let Some(args) = &self.args {
            out.push('{');
            for arg in args {
                if !is_identifier(arg) {
                    return Err(BuildError::InvalidArgument(arg.clone()));
                }
                out.push(' ');
                out.push_str(arg);
                out.push(',');
            }
            out.push_str(" ... }:\n\n");
        }
        write_expr(&mut out, &self.body, 0, false)?;
        out.push('\n');
        Ok(out)
    }

    /// Écrit le fichier puis le passe à `nixfmt` s'il est disponible. Si
    /// `nixfmt` est absent ou échoue, la sortie de [`render`](Self::render)
    /// est gardée telle quelle.
    ///
    /// ```
    /// use glfos_core::contract::NixFormatter;
    /// use glfos_core::PortError;
    /// use glfos_nix::{AttrSet, NixFile};
    ///
    /// struct NoNixfmt;
    /// impl NixFormatter for NoNixfmt {
    ///     fn is_available(&self) -> bool { false }
    ///     fn format(&self, _: &str) -> Result<String, PortError> {
    ///         Err(PortError::Unavailable("nixfmt".into()))
    ///     }
    /// }
    /// let file = NixFile::module(&[], AttrSet::new().with("a", 1));
    /// assert_eq!(file.render_with(&NoNixfmt).unwrap(), file.render().unwrap());
    /// ```
    pub fn render_with(&self, formatter: &dyn NixFormatter) -> Result<String, BuildError> {
        let own = self.render()?;
        if !formatter.is_available() {
            return Ok(own);
        }
        match formatter.format(&own) {
            Ok(formatted) if !formatted.trim().is_empty() => Ok(formatted),
            _ => Ok(own),
        }
    }
}

/// Vrai si `s` est un identifiant Nix utilisable sans guillemets.
///
/// ```
/// use glfos_nix::builder::is_identifier;
/// assert!(is_identifier("allowedTCPPorts"));
/// assert!(is_identifier("cifs-utils"));
/// assert!(!is_identifier("/media/data"));
/// assert!(!is_identifier("in"));
/// ```
pub fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '\'' | '-'))
        && !KEYWORDS.contains(&s)
}

/// Chaîne Nix entre guillemets, échappée : `\`, `"`, `${` (et `$${`), fins
/// de ligne et tabulations. Reprise de `nix_string` de glf-customizer.
///
/// ```
/// use glfos_nix::builder::quote;
/// assert_eq!(quote("C:\\ \"x\" ${y} $z").unwrap(), r#""C:\\ \"x\" \${y} $z""#);
/// assert!(quote("a\0b").is_err());
/// ```
pub fn quote(value: &str) -> Result<String, BuildError> {
    if value.contains('\0') {
        return Err(BuildError::NulInString);
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' if chars.peek() == Some(&'{') => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

/// Clé d'attribut : identifiant nu, sinon chaîne entre guillemets.
fn key(k: &str) -> Result<String, BuildError> {
    if is_identifier(k) {
        Ok(k.to_owned())
    } else {
        quote(k)
    }
}

fn check_path(p: &str) -> Result<(), BuildError> {
    let rest = p
        .strip_prefix("./")
        .or_else(|| p.strip_prefix("../"))
        .or_else(|| p.strip_prefix('/'))
        .ok_or_else(|| BuildError::InvalidPath(p.to_owned()))?;
    let ok = !rest.is_empty()
        && rest.split('/').all(|seg| {
            !seg.is_empty()
                && seg
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
        });
    if ok {
        Ok(())
    } else {
        Err(BuildError::InvalidPath(p.to_owned()))
    }
}

fn check_var(v: &str) -> Result<(), BuildError> {
    if !v.is_empty() && v.split('.').all(is_identifier) {
        Ok(())
    } else {
        Err(BuildError::InvalidIdentifier(v.to_owned()))
    }
}

fn pad(out: &mut String, indent: usize) {
    for _ in 0..indent {
        out.push_str("  ");
    }
}

/// Vrai si l'expression s'écrit sur une ligne courte, sans structure.
fn is_simple(e: &Expr) -> bool {
    match e {
        Expr::Null | Expr::Bool(_) | Expr::Int(_) | Expr::Path(_) | Expr::Var(_) => true,
        Expr::Str(s) => s.len() <= MAX_INLINE_WIDTH,
        Expr::List(items) => items.is_empty(),
        Expr::Attrs(set) => set.is_empty(),
        Expr::Multiline(_) | Expr::Apply(..) => false,
    }
}

/// Vrai si l'expression doit être parenthésée dans une liste ou comme
/// argument.
fn needs_parens(e: &Expr) -> bool {
    matches!(e, Expr::Apply(..)) || matches!(e, Expr::Int(i) if *i < 0)
}

/// Écrit `e`. `indent` : niveau de la ligne courante ; `nested` : dans une
/// liste ou comme argument (parenthèses si besoin).
fn write_expr(out: &mut String, e: &Expr, indent: usize, nested: bool) -> Result<(), BuildError> {
    if nested && needs_parens(e) {
        out.push('(');
        write_expr(out, e, indent, false)?;
        out.push(')');
        return Ok(());
    }
    match e {
        Expr::Null => out.push_str("null"),
        Expr::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Expr::Int(i) => out.push_str(&i.to_string()),
        Expr::Str(s) => out.push_str(&quote(s)?),
        Expr::Multiline(s) => write_multiline(out, s, indent)?,
        Expr::Path(p) => {
            check_path(p)?;
            out.push_str(p);
        }
        Expr::Var(v) => {
            check_var(v)?;
            out.push_str(v);
        }
        Expr::List(items) => write_list(out, items, indent)?,
        Expr::Attrs(set) => write_attrs(out, set, indent)?,
        Expr::Apply(f, args) => {
            write_expr(out, f, indent, true)?;
            for arg in args {
                out.push(' ');
                write_expr(out, arg, indent, true)?;
            }
        }
    }
    Ok(())
}

fn write_multiline(out: &mut String, s: &str, indent: usize) -> Result<(), BuildError> {
    if s.contains('\0') {
        return Err(BuildError::NulInString);
    }
    // Repli sur une chaîne entre guillemets quand la forme `''…''` ne
    // redonnerait pas exactement la valeur : Nix retire l'indentation
    // commune (espaces en tête de toutes les lignes) et termine toujours
    // la valeur par une fin de ligne.
    let body = match s.strip_suffix('\n') {
        Some(body) if !body.is_empty() => body,
        _ => {
            out.push_str(&quote(s)?);
            return Ok(());
        }
    };
    let risky = body
        .split('\n')
        .any(|l| !l.is_empty() && l.trim_start_matches(' ').is_empty())
        || body
            .split('\n')
            .filter(|l| !l.is_empty())
            .all(|l| l.starts_with(' '));
    if risky {
        out.push_str(&quote(s)?);
        return Ok(());
    }
    out.push_str("''\n");
    for line in body.split('\n') {
        if !line.is_empty() {
            pad(out, indent + 1);
            let mut chars = line.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\'' if chars.peek() == Some(&'\'') => {
                        chars.next();
                        out.push_str("'''");
                    }
                    '$' if chars.peek() == Some(&'{') => out.push_str("''$"),
                    '\r' => out.push_str("''\\r"),
                    '\t' => out.push_str("''\\t"),
                    c => out.push(c),
                }
            }
        }
        out.push('\n');
    }
    pad(out, indent);
    out.push_str("''");
    Ok(())
}

fn write_list(out: &mut String, items: &[Expr], indent: usize) -> Result<(), BuildError> {
    if items.is_empty() {
        out.push_str("[ ]");
        return Ok(());
    }
    if items.iter().all(is_simple) {
        let mut line = String::from("[");
        for item in items {
            line.push(' ');
            write_expr(&mut line, item, indent, true)?;
        }
        line.push_str(" ]");
        if line.len() + indent * 2 <= MAX_INLINE_WIDTH {
            out.push_str(&line);
            return Ok(());
        }
    }
    out.push_str("[\n");
    for item in items {
        pad(out, indent + 1);
        write_expr(out, item, indent + 1, true)?;
        out.push('\n');
    }
    pad(out, indent);
    out.push(']');
    Ok(())
}

fn write_attrs(out: &mut String, set: &AttrSet, indent: usize) -> Result<(), BuildError> {
    if set.is_empty() {
        out.push_str("{ }");
        return Ok(());
    }
    out.push_str("{\n");
    for (k, entry) in &set.entries {
        if let Some(comment) = &entry.comment {
            for line in crate::text::comment_lines(comment) {
                pad(out, indent + 1);
                out.push('#');
                if !line.is_empty() {
                    out.push(' ');
                    out.push_str(&line);
                }
                out.push('\n');
            }
        }
        pad(out, indent + 1);
        // Notation pointée tant que l'attrset n'a qu'un attribut sans
        // commentaire : `a.b.c = v;`.
        out.push_str(&key(k)?);
        let mut value = &entry.value;
        while let Expr::Attrs(inner) = value {
            let mut it = inner.entries.iter();
            match (it.next(), it.next()) {
                (Some((k2, e2)), None) if e2.comment.is_none() => {
                    out.push('.');
                    out.push_str(&key(k2)?);
                    value = &e2.value;
                }
                _ => break,
            }
        }
        out.push_str(" = ");
        write_expr(out, value, indent + 1, false)?;
        out.push_str(";\n");
    }
    pad(out, indent);
    out.push('}');
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::{literal, NixDocument};
    use crate::Literal;

    #[test]
    fn comment_line_breaks_are_neutralised() {
        for sep in [
            "\r", "\n", "\r\n", "\u{85}", "\u{2028}", "\u{2029}", "\u{0B}", "\u{0C}",
        ] {
            let mut set = AttrSet::new().with("a", 1);
            set.comment("a", format!("x{sep}evil = 1;\u{1}y"));
            let out = NixFile::module(&["lib"], set).render().unwrap();
            assert!(!out
                .contains(['\r', '\u{85}', '\u{2028}', '\u{2029}', '\u{0B}', '\u{0C}', '\u{1}']));
            for l in out.lines().filter(|l| l.contains("evil")) {
                assert!(l.trim_start().starts_with('#'), "{l:?}");
            }
        }
    }

    #[test]
    fn control_chars_in_strings_and_keys_are_neutralised() {
        // Dans une chaîne, NEL et U+2028 sont inertes et restent fidèles.
        assert_eq!(quote("a\u{85}\u{2028}").unwrap(), "\"a\u{85}\u{2028}\"");
        assert_eq!(quote("a\rb\n").unwrap(), "\"a\\rb\\n\"");
        assert!(!key("k\r= 1; x").unwrap().contains('\r'));
    }

    proptest::proptest! {
        #[test]
        fn any_comment_stays_a_comment(text in "\\PC*|[\\x00-\\x20\u{85}\u{2028}\u{2029}a-z=;]*") {
            let mut set = AttrSet::new().with("a", 1);
            set.comment("a", text);
            let out = NixFile::module(&["lib"], set).render().unwrap();
            for l in out.lines().skip(1) {
                let t = l.trim_start();
                proptest::prop_assert!(
                    t.starts_with('#') || t.starts_with("a =") || t.starts_with('{')
                        || t.starts_with('}') || t.is_empty(),
                    "{l:?}"
                );
            }
            let bad = out.contains(['\r', '\u{85}', '\u{2028}', '\u{2029}']);
            proptest::prop_assert!(!bad);
        }
    }

    fn render(e: impl Into<Expr>) -> String {
        e.into().render().unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn strings_round_trip_through_the_parser() {
        for s in [
            "plain",
            "quote \" back\\slash ${interp} $x é",
            "tab\tnew\nline\r",
            "$${x} ''",
            "",
        ] {
            let nix = render(s);
            let doc = NixDocument::parse(&nix).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                doc.expr().and_then(|e| literal(&e)),
                Some(Literal::String(s.into())),
                "{nix}"
            );
        }
    }

    #[test]
    fn multiline_round_trips() {
        for s in [
            "a\n  b ${c} '' d\n",
            "one line",
            "x\n\ny\n",
            "  indented\n",
            "a\n   \nb\n",
            "",
        ] {
            let nix = render(Expr::multiline(s));
            let doc = NixDocument::parse(&nix).unwrap_or_else(|e| panic!("{e}"));
            let got = doc.expr().and_then(|e| literal(&e));
            let want = s.to_owned();
            assert_eq!(got, Some(Literal::String(want)), "{nix}");
        }
    }

    #[test]
    fn keys_are_quoted_when_needed() {
        let set = AttrSet::new()
            .with("in", 1)
            .with("a b", 2)
            .with("ok-key", 3);
        assert_eq!(
            render(set),
            "{\n  \"a b\" = 2;\n  \"in\" = 1;\n  ok-key = 3;\n}"
        );
    }

    #[test]
    fn dotted_collapse_stops_at_comments_and_multiple_keys() {
        let mut inner = AttrSet::new().with("enable", true);
        inner.comment("enable", "c");
        let set = AttrSet::new().with("a", AttrSet::new().with("b", inner));
        assert_eq!(
            render(set),
            "{\n  a.b = {\n    # c\n    enable = true;\n  };\n}"
        );
    }

    #[test]
    fn long_lists_are_split() {
        let items: Vec<Expr> = (0..30).map(|i| Expr::string(format!("item{i}"))).collect();
        let out = render(Expr::List(items));
        assert!(out.starts_with("[\n  \"item0\"\n"));
        let nested = Expr::list([Expr::mk_force(true)]);
        assert_eq!(render(nested), "[\n  (lib.mkForce true)\n]");
    }

    #[test]
    fn invalid_values_are_reported() {
        assert_eq!(
            Expr::path("GLF-Apps").render(),
            Err(BuildError::InvalidPath("GLF-Apps".into()))
        );
        assert_eq!(
            Expr::path("./a//b").render(),
            Err(BuildError::InvalidPath("./a//b".into()))
        );
        assert!(Expr::var("a..b").render().is_err());
        assert!(Expr::var("let").render().is_err());
        assert!(NixFile::module(&["a b"], AttrSet::new()).render().is_err());
    }

    #[test]
    fn output_is_deterministic_and_parses() {
        let build = || {
            let mut fs = AttrSet::new();
            fs.insert_path(
                &["fileSystems", "/media/data", "device"],
                "/dev/disk/by-uuid/x",
            );
            fs.insert_path(
                &["fileSystems", "/media/data", "options"],
                Expr::list(["nofail"]),
            );
            fs.insert_path(&["fileSystems", "/media/data", "fsType"], "ext4");
            fs.insert(
                "environment",
                AttrSet::new().with("systemPackages", Expr::list([Expr::var("pkgs.cifs-utils")])),
            );
            NixFile::module(&["config", "lib", "pkgs"], fs)
                .with_header(Header::new("disks", 1))
                .render()
                .unwrap_or_default()
        };
        let a = build();
        assert_eq!(a, build());
        assert!(NixDocument::parse(&a).is_ok(), "{a}");
        assert!(a.contains("  fileSystems.\"/media/data\" = {\n    device = \"/dev/disk/by-uuid/x\";\n    fsType = \"ext4\";\n    options = [ \"nofail\" ];\n  };\n"), "{a}");
    }
}
