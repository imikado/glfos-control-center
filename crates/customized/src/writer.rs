//! Écriture de `customized.nix` : contenu des régions `glf-customizer
//! managed` et `glf-customizer persistent`, et plan d'édition du fichier.
//!
//! Le contenu des régions est celui de glf-customizer (`nix_writer.rs`), octet
//! pour octet. Différences voulues avec glf-customizer, qui en avait deux
//! bogues (corpus, `tests/corpus/README.md`) :
//!
//! - **un fichier sans marqueurs n'est plus remplacé** : la région est
//!   ajoutée dans le module existant, le reste est conservé ;
//! - **le module produit reste valable pour NixOS** : la forme classique
//!   (`config = lib.mkMerge [ … ]`) exige que le module n'ait pas d'autre
//!   réglage au premier niveau. Si l'utilisateur en a ajouté hors des régions,
//!   la région gérée est écrite en forme *plate* (`glf.profile = …;`, sans
//!   garde `optionalAttrs`), qui s'accommode d'`imports` et de réglages à la
//!   main ; si le fichier définit lui-même `config`, l'écriture est refusée
//!   ([`EditError::ForeignConfig`]) au lieu de produire un module refusé.
//!
//! Le texte hors des régions est gardé à l'octet près (`\r\n`, absence de fin
//! de ligne finale), par `glfos_nix::regions`.

use std::collections::BTreeSet;

use glfos_nix::regions::{self, RegionKind};
use glfos_nix::rnix::ast::HasEntry;
use glfos_nix::syntax::{self, AstNode};
use glfos_nix::NixDocument;

use crate::accounts::{self, Accounts, ManagedAccount, ADMIN_GROUP};

/// Nom de la région gérée dans `FileOp::EditRegion::region`.
pub const MANAGED_REGION: &str = "glf-customizer managed";
/// Nom de la région persistante dans `FileOp::EditRegion::region`.
pub const PERSISTENT_REGION: &str = "glf-customizer persistent";

/// Forme de la région gérée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// `config = lib.mkMerge [ (lib.optionalAttrs (lib.hasAttrByPath …) { … }) … ];`
    /// Forme de glf-customizer : chaque option est ignorée quand elle n'existe
    /// pas dans le GLF OS installé (retour arrière).
    Classic,
    /// `glf.profile = …;` à plat, pour un module qui a d'autres réglages.
    Flat,
}

/// Ce que la région gérée doit contenir.
#[derive(Debug, Clone, Copy)]
pub struct ManagedInput<'a> {
    /// Profil (`glf.profile`).
    pub profile: &'a str,
    /// Bureau (`glf.environment.type`).
    pub desktop: &'a str,
    /// Surcharges `glf.features.<chemin>` (chemin, valeur).
    pub overrides: &'a [(String, bool)],
    /// Affectations du mode avancé (chemin pointé, valeur Nix déjà validée
    /// contre le catalogue : voir [`AdvancedCatalog::assignments`](crate::AdvancedCatalog::assignments)).
    pub advanced: &'a [(String, String)],
}

fn push_guarded_option(output: &mut String, path: &str, value: &str) {
    let attr_path = path
        .split('.')
        .map(|part| format!("\"{part}\""))
        .collect::<Vec<_>>()
        .join(" ");
    output.push_str(&format!(
        "    (lib.optionalAttrs (lib.hasAttrByPath [ {attr_path} ] options) {{\n      {path} = {value};\n    }})\n"
    ));
}

/// Les affectations de la région : chemin et valeur Nix.
fn assignments(input: &ManagedInput<'_>) -> Vec<(String, String, bool)> {
    let mut out = vec![
        (
            "glf.profile".to_owned(),
            format!("\"{}\"", input.profile),
            false,
        ),
        (
            "glf.environment.type".to_owned(),
            format!("lib.mkForce \"{}\"", input.desktop),
            false,
        ),
    ];
    for (path, val) in input.overrides {
        out.push((
            format!("glf.features.{path}"),
            format!("lib.mkForce {val}"),
            false,
        ));
    }
    for (path, value) in input.advanced {
        out.push((path.clone(), format!("lib.mkForce {value}"), true));
    }
    out
}

/// Contenu (sans marqueurs) de la région gérée.
///
/// ```
/// use glfos_customized::writer::{managed_body, ManagedInput, Style};
/// let input = ManagedInput { profile: "mini", desktop: "gnome", overrides: &[], advanced: &[] };
/// let body = managed_body(&input, Style::Classic);
/// assert!(body.starts_with("  config = lib.mkMerge [\n"));
/// assert!(body.contains("      glf.profile = \"mini\";\n"));
/// assert!(managed_body(&input, Style::Flat).starts_with("  glf.profile = \"mini\";\n"));
/// ```
pub fn managed_body(input: &ManagedInput<'_>, style: Style) -> String {
    let mut s = String::new();
    let mut advanced_marked = false;
    match style {
        Style::Classic => s.push_str("  config = lib.mkMerge [\n"),
        Style::Flat => {}
    }
    for (path, value, advanced) in assignments(input) {
        if advanced && !advanced_marked {
            advanced_marked = true;
            s.push_str(match style {
                Style::Classic => "    # advanced\n",
                Style::Flat => "  # advanced\n",
            });
        }
        match style {
            Style::Classic => push_guarded_option(&mut s, &path, &value),
            Style::Flat => s.push_str(&format!("  {path} = {value};\n")),
        }
    }
    if style == Style::Classic {
        s.push_str("  ];\n");
    }
    s
}

/// Région gérée complète, marqueurs compris (forme classique), comme
/// `render_region` de glf-customizer.
pub fn render_managed(input: &ManagedInput<'_>) -> String {
    regions::render(RegionKind::Managed, &managed_body(input, Style::Classic))
}

/// Chaîne Nix entre guillemets : `\\`, `"` et `${` échappés ; les caractères
/// de contrôle, refusés en amont, le sont aussi.
///
/// ```
/// use glfos_customized::writer::nix_string;
/// assert_eq!(nix_string("a\"b${c}\\"), "\"a\\\"b\\${c}\\\\\"");
/// ```
pub fn nix_string(value: &str) -> String {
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
    out
}

/// Lit une chaîne écrite par [`nix_string`] en tête de `input` ; renvoie la
/// valeur et la suite.
fn parse_nix_string(input: &str) -> Option<(String, &str)> {
    let mut chars = input.strip_prefix('"')?.char_indices();
    let mut out = String::new();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &input[i + 2..])),
            '\\' => out.push(match chars.next()?.1 {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            }),
            c => out.push(c),
        }
    }
    None
}

fn nix_list<'a>(items: impl IntoIterator<Item = &'a String>) -> String {
    let mut out = String::from("[");
    for item in items {
        out.push_str(&format!(" \"{item}\""));
    }
    out.push_str(" ]");
    out
}

fn parse_nix_list(input: &str) -> Option<BTreeSet<String>> {
    let inner = input.strip_prefix('[')?.strip_suffix(']')?;
    inner
        .split_whitespace()
        .map(|item| {
            item.strip_prefix('"')
                .and_then(|i| i.strip_suffix('"'))
                .filter(|i| accounts::is_account_name(i))
                .map(str::to_string)
        })
        .collect()
}

/// Contenu (sans marqueurs) de la région persistante : nom de la machine
/// (chemin pointé et valeur validée) et comptes. Un ancien Customizer ne
/// réécrit que la région gérée et recopie le reste du fichier : ces réglages
/// survivent à un retour arrière. La région gérée définissant déjà `config`,
/// ils passent par `imports`. `None` quand il n'y a rien à écrire.
///
/// ```
/// use glfos_customized::writer::persistent_body;
/// use glfos_customized::accounts::Accounts;
/// let body = persistent_body(Some(("networking.hostName", "glf-host")), &Accounts::default()).unwrap();
/// assert!(body.contains("      networking.hostName = lib.mkForce \"glf-host\";\n"));
/// assert!(persistent_body(None, &Accounts::default()).is_none());
/// ```
pub fn persistent_body(text: Option<(&str, &str)>, accounts: &Accounts) -> Option<String> {
    let mut lines: Vec<String> = text
        .map(|(path, value)| format!("{path} = lib.mkForce {};", nix_string(value)))
        .into_iter()
        .collect();
    lines.extend(account_lines(accounts));
    if lines.is_empty() {
        return None;
    }
    let mut s = String::from("  imports = [\n    ({ lib, ... }: {\n");
    for line in lines {
        s.push_str(&format!("      {line}\n"));
    }
    s.push_str("    })\n  ];\n");
    Some(s)
}

/// Lignes de comptes de la région persistante (gérés, puis déclarés sans
/// suivi). Identifiants et groupes passent le motif (validés par root) ; une
/// valeur hors motif n'est jamais écrite.
fn account_lines(accounts: &Accounts) -> Vec<String> {
    let valid = |name: &String| accounts::is_account_name(name);
    let mut lines = Vec::new();
    let declared = accounts.managed.iter().chain(accounts.untracked.iter());
    for (name, account) in declared.filter(|(n, _)| valid(n)) {
        let groups: Vec<String> = account.extra_groups().into_iter().filter(valid).collect();
        lines.push(format!(
            "users.users.\"{name}\" = {{ isNormalUser = true; description = {}; extraGroups = {}; hashedPasswordFile = \"{}\"; }};",
            nix_string(&account.description),
            nix_list(&groups),
            accounts::hash_path(name),
        ));
    }
    for (name, groups) in &accounts.extra_groups {
        let groups: Vec<&String> = groups
            .iter()
            .filter(|g| valid(g) && *g != ADMIN_GROUP)
            .collect();
        if valid(name) && !groups.is_empty() && !accounts.declares(name) {
            lines.push(format!(
                "users.users.\"{name}\".extraGroups = {};",
                nix_list(groups)
            ));
        }
    }
    lines
}

/// Une ligne de comptes relue.
#[derive(Debug, PartialEq, Eq)]
pub enum AccountLine {
    /// Compte déclaré en entier.
    Managed(String, ManagedAccount),
    /// Groupes ajoutés à un compte existant.
    Groups(String, BTreeSet<String>),
}

/// Relit une ligne écrite par `account_lines` ; toute autre forme est ignorée.
pub fn parse_account_line(line: &str) -> Option<AccountLine> {
    let rest = line.trim().strip_prefix("users.users.\"")?;
    let (name, rest) = rest.split_once('"')?;
    if !accounts::is_account_name(name) {
        return None;
    }
    if let Some(list) = rest
        .strip_prefix(".extraGroups = ")
        .and_then(|r| r.strip_suffix(';'))
    {
        let mut groups = parse_nix_list(list)?;
        groups.remove(ADMIN_GROUP);
        return Some(AccountLine::Groups(name.to_string(), groups));
    }
    let rest = rest.strip_prefix(" = { isNormalUser = true; description = ")?;
    let (description, rest) = parse_nix_string(rest)?;
    let rest = rest.strip_prefix("; extraGroups = ")?;
    let end = rest.find(']')? + 1;
    let mut groups = parse_nix_list(&rest[..end])?;
    let tail = format!(
        "; hashedPasswordFile = \"{}\"; }};",
        accounts::hash_path(name)
    );
    if rest[end..] != tail {
        return None;
    }
    let admin = groups.remove(ADMIN_GROUP);
    Some(AccountLine::Managed(
        name.to_string(),
        ManagedAccount {
            description,
            admin,
            groups,
        },
    ))
}

/// Ce que le fichier contient hors des régions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    /// Région gérée présente.
    pub has_managed: bool,
    /// Région persistante présente.
    pub has_persistent: bool,
    /// `imports` défini hors des régions : la région persistante ne peut pas
    /// être écrite (attribut défini deux fois).
    pub foreign_imports: bool,
    /// `config` défini hors des régions : la région gérée ne peut pas être
    /// écrite sans produire un module refusé.
    pub foreign_config: bool,
    /// Autres attributs de premier niveau, hors des régions (`environment`,
    /// `services`…) : la région gérée est écrite à plat.
    pub foreign_attrs: Vec<String>,
}

impl Analysis {
    /// Forme de la région gérée à écrire pour ce fichier.
    pub fn style(&self) -> Style {
        if self.foreign_attrs.is_empty() {
            Style::Classic
        } else {
            Style::Flat
        }
    }
}

/// Le fichier n'a pas pu être édité.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// Erreur de syntaxe hors des régions, ou module qui n'est pas un
    /// attrset littéral : on ne devine pas où écrire.
    #[error("customized.nix is not understood: {0}")]
    NotRecognized(String),
    /// `config` défini hors de la région gérée.
    #[error("customized.nix defines `config` outside the managed region")]
    ForeignConfig,
    /// `imports` défini hors des régions (région persistante).
    #[error("customized.nix defines `imports` outside the managed regions")]
    ForeignImports,
    /// La région gérée écrirait une clé que le fichier définit déjà hors des
    /// régions : Nix refuserait le module (« attribute already defined »).
    /// La valeur n'est pas reprise à la place de l'utilisateur : il retire sa
    /// ligne à la main (ou la déplace dans `customConfig/default.nix`).
    #[error("customized.nix already sets `{0}` outside the managed region; remove that line by hand (or move it to customConfig/default.nix), then try again")]
    DuplicateSetting(String),
}

/// Texte privé de ses régions (marqueurs et contenu), pour lire ce que
/// l'utilisateur a écrit lui-même.
fn without_regions(content: &str) -> String {
    let mut text = content.to_owned();
    for kind in [RegionKind::Managed, RegionKind::Persistent] {
        if let Some(r) = regions::find(&text, kind) {
            text.replace_range(r.range, "");
        }
    }
    text
}

/// Première clé voulue par la région gérée que le fichier définit déjà hors des
/// régions, en notation pointée ou imbriquée (`glf.profile = …;` comme
/// `glf = { profile = …; };`). Deux chemins entrent en conflit quand l'un est
/// le préfixe de l'autre (ou qu'ils sont égaux) : deux attrsets littéraux se
/// fusionnent, mais pas une valeur et ses sous-attributs.
fn duplicated_key(content: &str, input: &ManagedInput<'_>) -> Result<Option<String>, EditError> {
    let outside = without_regions(content);
    let doc = NixDocument::parse(&outside).map_err(|e| EditError::NotRecognized(e.to_string()))?;
    let body = doc
        .module_body()
        .map_err(|e| EditError::NotRecognized(e.to_string()))?;
    let existing: Vec<Vec<String>> = syntax::bindings(&body)
        .into_iter()
        .filter(|b| !b.dynamic)
        .map(|b| b.path)
        .collect();
    for (path, _, _) in assignments(input) {
        let wanted: Vec<&str> = path.split('.').collect();
        let clash = existing
            .iter()
            .any(|have| have.iter().zip(&wanted).all(|(a, b)| a == b));
        if clash {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// Analyse un `customized.nix`.
///
/// ```
/// use glfos_customized::writer::{analyze, Style};
/// let text = "{ lib, ... }:\n{\n  imports = [ ./a.nix ];\n  services.flatpak.enable = true;\n  # >>> glf-customizer managed >>>\n  glf.profile = \"mini\";\n  # <<< glf-customizer managed <<<\n}\n";
/// let a = analyze(text).unwrap();
/// assert!(a.has_managed && a.foreign_imports && !a.foreign_config);
/// assert_eq!(a.foreign_attrs, ["services"]);
/// assert_eq!(a.style(), Style::Flat);
/// ```
pub fn analyze(content: &str) -> Result<Analysis, EditError> {
    let outside = without_regions(content);
    let doc = NixDocument::parse(&outside).map_err(|e| EditError::NotRecognized(e.to_string()))?;
    let body = doc
        .module_body()
        .map_err(|e| EditError::NotRecognized(e.to_string()))?;
    let mut foreign_imports = false;
    let mut foreign_config = false;
    let mut foreign_attrs = Vec::new();
    for binding in syntax::direct_bindings(&body) {
        match binding.path.first().map(String::as_str) {
            Some("imports") => foreign_imports = true,
            Some("config") => foreign_config = true,
            Some(other) if !foreign_attrs.iter().any(|a| a == other) => {
                foreign_attrs.push(other.to_owned());
            }
            _ => {}
        }
    }
    // `inherit x;` au premier niveau est aussi un réglage de l'utilisateur.
    if body.inherits().next().is_some() {
        foreign_attrs.push("inherit".to_owned());
    }
    Ok(Analysis {
        has_managed: regions::find(content, RegionKind::Managed).is_some(),
        has_persistent: regions::find(content, RegionKind::Persistent).is_some(),
        foreign_imports,
        foreign_config,
        foreign_attrs,
    })
}

/// Édition à appliquer à `customized.nix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Remplacer le contenu d'une région existante : `FileOp::EditRegion`,
    /// qui se combine avec les éditions des autres panneaux.
    Region {
        /// Nom de la région du plan ([`MANAGED_REGION`], [`PERSISTENT_REGION`]).
        region: &'static str,
        /// Nouveau contenu, sans marqueurs.
        body: String,
    },
    /// Fichier complet à écrire (`FileOp::Write`) : fichier absent, région
    /// à créer ou à retirer, en-tête à compléter.
    Whole(String),
}

/// Modèle d'un `customized.nix` neuf, dont la région gérée est `region`.
fn default_template(region: &str) -> String {
    format!(
        "# Fichier de personnalisation gere par GLF Customizer.\n# La region balisee est reecrite automatiquement ; ne pas l'editer a la main.\n# Pour des reglages manuels libres, utiliser customConfig/default.nix.\n\n{{ lib, options, ... }}:\n\n{{\n{region}}}\n"
    )
}

/// S'assure que l'en-tête du module déclare les arguments `names` : les
/// régions récentes consultent `options` pour ignorer les clés absentes lors
/// d'un retour vers un ancien GLF OS, et `lib` sert à `lib.mkForce`. Met à
/// niveau l'en-tête des fichiers produits par les anciennes versions sans
/// toucher au contenu de l'utilisateur.
fn ensure_arguments(mut content: String, names: &[&str]) -> String {
    if let Ok(doc) = NixDocument::parse(&content) {
        if let Some(expr) = doc.expr() {
            if !matches!(expr, glfos_nix::rnix::ast::Expr::Lambda(_)) {
                // Module sans en-tête de fonction : il n'a ni `lib` ni
                // `options`, que la région utilise.
                let at = usize::from(expr.syntax().text_range().start());
                let mut args: Vec<&str> = names.to_vec();
                args.sort_by_key(|n| *n != "lib");
                content.insert_str(at, &format!("{{ {}, ... }}:\n", args.join(", ")));
                return content;
            }
        }
    }
    let Some(end) = content.find("}:") else {
        return content;
    };
    let Some(open) = content[..end].find('{') else {
        return content;
    };
    let header = &content[..end];
    let missing: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| {
            !header
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-'))
                .any(|word| word == *name)
        })
        .collect();
    if !missing.is_empty() {
        let insert: String = missing.iter().map(|n| format!(" {n},")).collect();
        content.insert_str(open + 1, &insert);
    }
    content
}

/// Insère `region` dans le module, juste avant l'accolade fermante de
/// l'attrset du module (le fichier n'a pas de région à laquelle l'accrocher).
fn insert_before_closing(content: &str, region: &str) -> Result<String, EditError> {
    let doc = NixDocument::parse(content).map_err(|e| EditError::NotRecognized(e.to_string()))?;
    let body = doc
        .module_body()
        .map_err(|e| EditError::NotRecognized(e.to_string()))?;
    let close = body
        .r_curly_token()
        .ok_or_else(|| EditError::NotRecognized("missing closing brace".into()))?;
    let at = usize::from(close.text_range().start());
    let mut out = String::with_capacity(content.len() + region.len() + 1);
    out.push_str(&content[..at]);
    if at > 0 && !content[..at].ends_with('\n') {
        out.push('\n');
    }
    out.push_str(region);
    out.push_str(&content[at..]);
    Ok(out)
}

/// Édition de la région gérée.
///
/// - fichier absent : modèle complet ;
/// - région présente : contenu remplacé ([`Edit::Region`]), ou fichier
///   complet si l'en-tête doit gagner `options` / `lib` ;
/// - **région absente : ajoutée dans le module, le reste du fichier est
///   conservé** (glf-customizer le remplaçait en entier).
///
/// Refus : [`EditError::ForeignConfig`] et [`EditError::NotRecognized`].
///
/// ```
/// use glfos_customized::writer::{plan_managed, Edit, ManagedInput};
/// let input = ManagedInput { profile: "mini", desktop: "gnome", overrides: &[], advanced: &[] };
/// // Fichier de l'utilisateur sans marqueurs : conservé.
/// let Edit::Whole(out) = plan_managed(Some("{ lib, ... }:\n{\n  services.flatpak.enable = true;\n}\n"), &input).unwrap() else { panic!() };
/// assert!(out.contains("  services.flatpak.enable = true;\n"));
/// assert!(out.contains(">>> glf-customizer managed >>>"));
/// ```
pub fn plan_managed(existing: Option<&str>, input: &ManagedInput<'_>) -> Result<Edit, EditError> {
    let Some(content) = existing else {
        let region = regions::render(RegionKind::Managed, &managed_body(input, Style::Classic));
        return Ok(Edit::Whole(default_template(&region)));
    };
    let analysis = analyze(content)?;
    if analysis.foreign_config {
        return Err(EditError::ForeignConfig);
    }
    if let Some(key) = duplicated_key(content, input)? {
        return Err(EditError::DuplicateSetting(key));
    }
    let style = analysis.style();
    let body = managed_body(input, style);
    let wanted: &[&str] = match style {
        Style::Classic => &["options", "lib"],
        Style::Flat => &["lib"],
    };
    let updated = if analysis.has_managed {
        regions::replace(
            content,
            RegionKind::Managed,
            &regions::render(RegionKind::Managed, &body),
        )
        .ok_or_else(|| EditError::NotRecognized("managed region not found".into()))?
    } else {
        insert_before_closing(content, &regions::render(RegionKind::Managed, &body))?
    };
    let upgraded = ensure_arguments(updated.clone(), wanted);
    if analysis.has_managed && upgraded == updated {
        return Ok(Edit::Region {
            region: MANAGED_REGION,
            body,
        });
    }
    Ok(Edit::Whole(upgraded))
}

/// Édition de la région persistante (`body` : [`persistent_body`]).
///
/// `Ok(None)` : rien à faire (pas de région, rien à écrire). Refus
/// [`EditError::ForeignImports`] si `customized.nix` définit `imports` hors
/// des régions et qu'il y a quelque chose à écrire.
pub fn plan_persistent(
    existing: Option<&str>,
    body: Option<&str>,
) -> Result<Option<Edit>, EditError> {
    let Some(content) = existing else {
        return Ok(body.map(|b| {
            let managed = regions::render(RegionKind::Managed, "  config = lib.mkMerge [\n  ];\n");
            let persistent = regions::render(RegionKind::Persistent, b);
            Edit::Whole(default_template(&format!("{managed}{persistent}")))
        }));
    };
    let analysis = analyze(content)?;
    if body.is_some() && analysis.foreign_imports {
        return Err(EditError::ForeignImports);
    }
    match (analysis.has_persistent, body) {
        (false, None) => Ok(None),
        (true, Some(body)) => Ok(Some(Edit::Region {
            region: PERSISTENT_REGION,
            body: body.to_owned(),
        })),
        (true, None) => Ok(Some(Edit::Whole(regions::place_after(
            content,
            RegionKind::Persistent,
            None,
            RegionKind::Managed,
        )))),
        (false, Some(body)) => {
            let region = regions::render(RegionKind::Persistent, body);
            let text = if analysis.has_managed {
                regions::place_after(
                    content,
                    RegionKind::Persistent,
                    Some(&region),
                    RegionKind::Managed,
                )
            } else {
                insert_before_closing(content, &region)?
            };
            Ok(Some(Edit::Whole(text)))
        }
    }
}

impl Edit {
    /// Contenu final du fichier si l'édition est appliquée à `existing`.
    pub fn apply(&self, existing: Option<&str>) -> Option<String> {
        match self {
            Edit::Whole(text) => Some(text.clone()),
            Edit::Region { region, body } => {
                let kind = if *region == MANAGED_REGION {
                    RegionKind::Managed
                } else {
                    RegionKind::Persistent
                };
                regions::replace(existing?, kind, &regions::render(kind, body))
            }
        }
    }
}
