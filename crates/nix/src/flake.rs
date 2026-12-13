//! Lecture de `/etc/nixos/flake.nix` et changement de canal (spec §4.5).
//!
//! - [`schema`] : en-tête `# GLF-FLAKE-SCHEMA: <n>`, géré par glf-os et
//!   glf-update. Le Control Center n'écrit dans le flake que si le schéma est
//!   connu ([`SUPPORTED_SCHEMAS`]).
//! - [`configuration_name`] : `nixosConfigurations.<nom>`, **même lecture que
//!   glf-update 1.5.0** (`_detect_flake_name`) et que glf-customizer, avec ou
//!   sans guillemets, `GLF-OS` par défaut.
//! - [`channel`] et [`rewrite_channel`] : canal (`ref` de l'input `glf`) et
//!   réécriture idempotente de `glf.url` / `glf-channels.url` (reprise de
//!   glf-customizer, `rewrite_channel_content`).
//!
//! Ces lectures suivent volontairement les lectures ligne à ligne de
//! glf-update, qui fait foi pour le flake : le Control Center doit trouver le
//! même nom et le même canal que lui.

use std::fmt;
use std::str::FromStr;

use rnix::ast;
use rowan::ast::AstNode;

use crate::syntax::{self, NixDocument};

/// Schémas de flake connus.
pub const SUPPORTED_SCHEMAS: &[u32] = &[2];

/// Nom de la configuration par défaut.
pub const DEFAULT_CONFIGURATION: &str = "GLF-OS";

/// Début de la ligne de schéma.
pub const SCHEMA_PREFIX: &str = "# GLF-FLAKE-SCHEMA:";

/// Le flake ne peut pas être modifié.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FlakeError {
    /// Schéma inconnu : le Control Center n'écrit pas et signale qu'une mise
    /// à jour est nécessaire.
    #[error("unsupported GLF-FLAKE-SCHEMA {0}: an update of GLF OS Control Center is required")]
    UnsupportedSchema(u32),
    /// Input attendu introuvable (`glf.url` ou `glf-channels.url`).
    #[error("flake input {0} not found")]
    MissingInput(&'static str),
}

/// Schéma déclaré par l'en-tête, lu comme glf-update (`_flake_schema`) :
/// première ligne qui commence par `# GLF-FLAKE-SCHEMA:`, chiffres qui
/// suivent ; **1** si l'en-tête manque ou n'a pas de nombre.
///
/// ```
/// use glfos_nix::flake::schema;
/// assert_eq!(schema("# GLF-FLAKE-SCHEMA: 2\n{ }"), 2);
/// assert_eq!(schema("{ }"), 1);
/// assert_eq!(schema("# GLF-FLAKE-SCHEMA:3 (futur)\n"), 3);
/// ```
pub fn schema(source: &str) -> u32 {
    source
        .lines()
        .find_map(|l| l.strip_prefix(SCHEMA_PREFIX))
        .and_then(|rest| {
            let digits: String = rest
                .trim_start_matches([' ', '\t'])
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        })
        .unwrap_or(1)
}

/// Vrai si le schéma du flake est connu ([`SUPPORTED_SCHEMAS`]).
///
/// ```
/// assert!(glfos_nix::flake::is_supported("# GLF-FLAKE-SCHEMA: 2\n{ }"));
/// assert!(!glfos_nix::flake::is_supported("# GLF-FLAKE-SCHEMA: 3\n{ }"));
/// assert!(!glfos_nix::flake::is_supported("{ }"));
/// ```
pub fn is_supported(source: &str) -> bool {
    SUPPORTED_SCHEMAS.contains(&schema(source))
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Nom de la configuration NixOS : sur la **première** ligne qui contient
/// `nixosConfigurations.`, premier nom qui suit (guillemets et espaces
/// ignorés, caractères `A-Za-z0-9_-`). `GLF-OS` si rien ne correspond.
/// Lecture identique à `_detect_flake_name` de glf-update 1.5.0.
///
/// ```
/// use glfos_nix::flake::configuration_name;
/// assert_eq!(configuration_name("nixosConfigurations.\"GLF-OS\" = x;"), "GLF-OS");
/// assert_eq!(configuration_name("nixosConfigurations.desk_1 = x;"), "desk_1");
/// assert_eq!(configuration_name("nixosConfigurations.${host} = x;"), "GLF-OS");
/// assert_eq!(configuration_name("{ }"), "GLF-OS");
/// ```
pub fn configuration_name(source: &str) -> String {
    const NEEDLE: &str = "nixosConfigurations.";
    let Some(line) = source.lines().find(|l| l.contains(NEEDLE)) else {
        return DEFAULT_CONFIGURATION.to_owned();
    };
    line.match_indices(NEEDLE)
        .find_map(|(i, _)| {
            let name: String = line[i + NEEDLE.len()..]
                .trim_start_matches(['"', ' '])
                .chars()
                .take_while(|c| is_name_char(*c))
                .collect();
            (!name.is_empty()).then_some(name)
        })
        .unwrap_or_else(|| DEFAULT_CONFIGURATION.to_owned())
}

/// Canal GLF OS pris en charge par le changement de canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    /// Canal stable.
    Main,
    /// Canal de test.
    Testing,
}

impl Channel {
    /// Tous les canaux.
    pub const ALL: [Channel; 2] = [Channel::Main, Channel::Testing];

    /// Nom du canal (`main`, `testing`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Channel::Main => "main",
            Channel::Testing => "testing",
        }
    }

    /// URL de l'input `glf`.
    pub const fn glf_url(self) -> &'static str {
        match self {
            Channel::Main => "git+https://framagit.org/gaming-linux-fr/glf-os/glf-os.git?ref=main",
            Channel::Testing => {
                "git+https://framagit.org/gaming-linux-fr/glf-os/glf-os.git?ref=testing"
            }
        }
    }

    /// URL de l'input `glf-channels`.
    pub const fn channels_url(self) -> &'static str {
        match self {
            Channel::Main => "git+https://framagit.org/gaming-linux-fr/glf-os/channels-glfos/glf-os-channels.git?ref=main",
            Channel::Testing => "git+https://framagit.org/gaming-linux-fr/glf-os/channels-glfos/testing-channels.git?ref=main",
        }
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Channel {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Channel::ALL
            .into_iter()
            .find(|c| c.as_str() == s)
            .ok_or_else(|| format!("unknown channel {s:?}"))
    }
}

/// Valeur entre guillemets de la première ligne non commentée `<input> = "…"`.
fn input_line<'a>(source: &'a str, input: &str) -> Option<&'a str> {
    source.lines().find(|l| {
        let t = l.trim_start();
        t.strip_prefix(input)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

/// Canal du flake : `ref` de l'input `glf` (`…/glf-os.git?ref=<canal>"`),
/// comme `_flake_channel` de glf-update. `None` si l'input pointe ailleurs ou
/// n'a pas de `ref` (le canal n'est alors pas reconnu, il n'est pas deviné).
///
/// ```
/// use glfos_nix::flake::channel;
/// let src = r#"  glf.url = "git+https://framagit.org/gaming-linux-fr/glf-os/glf-os.git?ref=testing"; # x"#;
/// assert_eq!(channel(src).as_deref(), Some("testing"));
/// assert_eq!(channel(r#"glf.url = "git+https://framagit.org/gaming-linux-fr/glf-os/glf-os.git";"#), None);
/// ```
pub fn channel(source: &str) -> Option<String> {
    const NEEDLE: &str = "/glf-os.git?ref=";
    let line = input_line(source, "glf.url")?;
    let start = line.rfind(NEEDLE)? + NEEDLE.len();
    let rest = &line[start..];
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))?;
    (end > 0 && rest[end..].starts_with('"')).then(|| rest[..end].to_owned())
}

/// Remplace la valeur entre guillemets d'une ligne `x.url = "…";`.
fn replace_url_value(line: &str, url: &str) -> Option<String> {
    let open = line.find('"')?;
    let close = line[open + 1..].find('"')? + open + 1;
    Some(format!("{}{url}{}", &line[..=open], &line[close..]))
}

/// Réécrit `glf.url` et `glf-channels.url` pour `target`. `Ok(None)` si le
/// flake est déjà sur ce canal (idempotent). Les lignes commentées et tout
/// le reste du fichier sont conservés à l'octet près. Refusé si le schéma est
/// inconnu ou si un des deux inputs manque.
///
/// ```
/// use glfos_nix::flake::{rewrite_channel, channel, Channel, FlakeError};
///
/// let main = format!(
///     "# GLF-FLAKE-SCHEMA: 2\n{{\n  inputs = {{\n    glf-channels.url = \"{}\"; # note\n    glf.url = \"{}\";\n    # glf.url = \"old\";\n  }};\n}}\n",
///     Channel::Main.channels_url(), Channel::Main.glf_url(),
/// );
/// assert_eq!(rewrite_channel(&main, Channel::Main), Ok(None));
/// let testing = rewrite_channel(&main, Channel::Testing).unwrap().unwrap();
/// assert_eq!(channel(&testing).as_deref(), Some("testing"));
/// assert!(testing.contains("testing-channels.git?ref=main\"; # note\n"));
/// assert!(testing.contains("    # glf.url = \"old\";\n"));
/// assert_eq!(rewrite_channel(&testing, Channel::Main).unwrap().as_deref(), Some(main.as_str()));
///
/// let future = main.replace("SCHEMA: 2", "SCHEMA: 3");
/// assert_eq!(rewrite_channel(&future, Channel::Testing), Err(FlakeError::UnsupportedSchema(3)));
/// ```
pub fn rewrite_channel(source: &str, target: Channel) -> Result<Option<String>, FlakeError> {
    let found = schema(source);
    if !SUPPORTED_SCHEMAS.contains(&found) {
        return Err(FlakeError::UnsupportedSchema(found));
    }
    for input in ["glf.url", "glf-channels.url"] {
        if input_line(source, input).is_none() {
            return Err(FlakeError::MissingInput(input));
        }
    }
    let mut changed = false;
    let mut out = String::with_capacity(source.len() + 32);
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let url = if trimmed.starts_with('#') {
            None
        } else if trimmed.starts_with("glf.url") {
            Some(target.glf_url())
        } else if trimmed.starts_with("glf-channels.url") {
            Some(target.channels_url())
        } else {
            None
        };
        match url.and_then(|u| replace_url_value(line, u)) {
            Some(new) if new != line => {
                changed = true;
                out.push_str(&new);
            }
            _ => out.push_str(line),
        }
    }
    Ok(changed.then_some(out))
}

/// Vrai si une liste `modules = [ … ]` du flake contient `./customized.nix`
/// (branchement de `customized.nix` par glf-os, §4.6). Lecture par l'arbre
/// syntaxique ; `false` si le flake ne se lit pas.
///
/// ```
/// use glfos_nix::flake::wires_customized;
/// assert!(wires_customized("{ outputs = x: { a = f { modules = [ ./configuration.nix ./customized.nix ]; }; }; }"));
/// assert!(!wires_customized("{ outputs = x: { a = f { modules = [ ./configuration.nix ]; }; }; }"));
/// assert!(!wires_customized("{ x = \"./customized.nix\"; }"));
/// ```
pub fn wires_customized(source: &str) -> bool {
    let Ok(doc) = NixDocument::parse(source) else {
        return false;
    };
    doc.root()
        .syntax()
        .descendants()
        .filter_map(ast::AttrpathValue::cast)
        .filter(|entry| {
            entry
                .attrpath()
                .and_then(|p| p.attrs().last())
                .and_then(|a| syntax::attr_key(&a))
                .as_deref()
                == Some("modules")
        })
        .filter_map(|entry| match entry.value()? {
            ast::Expr::List(list) => Some(list),
            _ => None,
        })
        .any(|list| {
            list.items()
                .any(|i| syntax::path_text(i.syntax()).as_deref() == Some("./customized.nix"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_follows_glf_update_on_the_first_line_only() {
        let src = "  # nixosConfigurations.${x}\n  nixosConfigurations.\"other\" = y;\n";
        // Première ligne qui contient le repère, sans nom valable : défaut,
        // comme glf-update (il s'arrête à cette ligne).
        assert_eq!(configuration_name(src), "GLF-OS");
        assert_eq!(
            configuration_name("a nixosConfigurations.${x} nixosConfigurations. \"b-1\""),
            "b-1"
        );
    }

    #[test]
    fn schema_is_read_on_its_own_line() {
        assert_eq!(
            schema("x\n# GLF-FLAKE-SCHEMA: 2\n# GLF-FLAKE-SCHEMA: 5\n"),
            2
        );
        assert_eq!(schema("  # GLF-FLAKE-SCHEMA: 2\n"), 1);
        assert_eq!(schema("# GLF-FLAKE-SCHEMA: x\n"), 1);
    }

    #[test]
    fn missing_inputs_are_refused() {
        let src = "# GLF-FLAKE-SCHEMA: 2\n{ inputs.glf.url = \"x\"; }\n";
        // `inputs.glf.url` ne commence pas par `glf.url` : non reconnu.
        assert_eq!(
            rewrite_channel(src, Channel::Main),
            Err(FlakeError::MissingInput("glf.url"))
        );
    }

    #[test]
    fn channel_names() {
        assert_eq!("testing".parse(), Ok(Channel::Testing));
        assert!("develop".parse::<Channel>().is_err());
        assert_eq!(Channel::Main.to_string(), "main");
    }
}
