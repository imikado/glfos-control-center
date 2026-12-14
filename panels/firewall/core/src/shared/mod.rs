//! Types partagés par les fonctionnalités du panneau (§4.8) : une règle de
//! pare-feu, son protocole et ses ports. Aucune E/S.
//!
//! Les fonctionnalités `rules` et `presets` échangent des `Rule` à travers ce
//! module, jamais en important les internes l'une de l'autre.

use serde::{Deserialize, Serialize};

/// Plus petit et plus grand numéro de port valides.
pub const MIN_PORT: u16 = 1;

/// Protocole d'une règle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    /// TCP seul.
    Tcp,
    /// UDP seul.
    Udp,
    /// TCP et UDP (deux entrées Nix pour une règle).
    Both,
}

impl Protocol {
    /// Libellé affiché (« TCP », « UDP », « TCP+UDP »).
    pub fn label(self) -> &'static str {
        match self {
            Protocol::Tcp => "TCP",
            Protocol::Udp => "UDP",
            Protocol::Both => "TCP+UDP",
        }
    }

    /// La règle ouvre-t-elle TCP ?
    pub fn has_tcp(self) -> bool {
        matches!(self, Protocol::Tcp | Protocol::Both)
    }

    /// La règle ouvre-t-elle UDP ?
    pub fn has_udp(self) -> bool {
        matches!(self, Protocol::Udp | Protocol::Both)
    }
}

/// Ports d'une règle : un port, une plage ou plusieurs ports.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortSpec {
    /// Un seul port.
    Single(u16),
    /// Plage `de-à` (bornes comprises).
    Range(u16, u16),
    /// Plusieurs ports isolés.
    Multiple(Vec<u16>),
}

impl PortSpec {
    /// Ports isolés d'après une liste : un seul élément donne `Single`, les
    /// doublons sont retirés (ordre gardé).
    pub fn from_list(list: &[u16]) -> Option<PortSpec> {
        let mut seen: Vec<u16> = Vec::new();
        for port in list {
            if !seen.contains(port) {
                seen.push(*port);
            }
        }
        match seen.as_slice() {
            [] => None,
            [one] => Some(PortSpec::Single(*one)),
            _ => Some(PortSpec::Multiple(seen)),
        }
    }

    /// Forme canonique, sans espace : `22`, `1714-1764`, `80,443`. C'est
    /// aussi le format des commentaires `# nfm:rule:` de l'ancienne
    /// application.
    pub fn key(&self) -> String {
        match self {
            PortSpec::Single(p) => p.to_string(),
            PortSpec::Range(a, b) => format!("{a}-{b}"),
            PortSpec::Multiple(ports) => ports
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(","),
        }
    }

    /// Relit [`key`](Self::key). `None` si le texte n'est pas une
    /// spécification de ports.
    pub fn parse_key(text: &str) -> Option<PortSpec> {
        let text = text.trim();
        if let Some((from, to)) = text.split_once('-') {
            return Some(PortSpec::Range(
                from.trim().parse().ok()?,
                to.trim().parse().ok()?,
            ));
        }
        let ports: Option<Vec<u16>> = text.split(',').map(|p| p.trim().parse().ok()).collect();
        PortSpec::from_list(&ports?)
    }

    /// Affichage (« 22 », « 1714-1764 », « 80, 443 »).
    pub fn display(&self) -> String {
        match self {
            PortSpec::Multiple(ports) => ports
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            other => other.key(),
        }
    }

    /// Ports isolés (vide pour une plage).
    pub fn singles(&self) -> Vec<u16> {
        match self {
            PortSpec::Single(p) => vec![*p],
            PortSpec::Multiple(ports) => ports.clone(),
            PortSpec::Range(..) => Vec::new(),
        }
    }

    /// Plage (`None` pour des ports isolés).
    pub fn range(&self) -> Option<(u16, u16)> {
        match self {
            PortSpec::Range(a, b) => Some((*a, *b)),
            _ => None,
        }
    }

    /// Forme normalisée pour comparer deux règles : ports triés et sans
    /// doublon.
    fn normalized(&self) -> PortSpec {
        match self {
            PortSpec::Multiple(ports) => {
                let mut sorted = ports.clone();
                sorted.sort_unstable();
                sorted.dedup();
                PortSpec::from_list(&sorted).unwrap_or_else(|| self.clone())
            }
            other => other.clone(),
        }
    }

    /// Vérifie les bornes : ports de 1 à 65535, plage croissante.
    pub fn check(&self) -> Result<(), String> {
        let bad = |p: u16| p < MIN_PORT;
        match self {
            PortSpec::Single(p) if bad(*p) => Err("Ports must be between 1 and 65535".into()),
            PortSpec::Range(a, b) if bad(*a) || bad(*b) => {
                Err("Ports must be between 1 and 65535".into())
            }
            PortSpec::Range(a, b) if a >= b => {
                Err("The start of the range must be lower than its end".into())
            }
            PortSpec::Multiple(ports) if ports.is_empty() => Err("Enter at least one port".into()),
            PortSpec::Multiple(ports) if ports.iter().any(|p| bad(*p)) => {
                Err("Ports must be between 1 and 65535".into())
            }
            _ => Ok(()),
        }
    }
}

/// Lit une liste de ports saisie (« 80, 443 », séparés par des virgules ou
/// des espaces). Tout ce qui n'est pas un port entre 1 et 65535 est refusé.
pub fn parse_port_list(text: &str) -> Result<Vec<u16>, String> {
    let mut ports = Vec::new();
    for token in text.split(|c: char| c == ',' || c.is_whitespace()) {
        if token.is_empty() {
            continue;
        }
        let port: u32 = token
            .parse()
            .map_err(|_| format!("{token:?} is not a port number"))?;
        match u16::try_from(port) {
            Ok(p) if p >= MIN_PORT => ports.push(p),
            _ => return Err("Ports must be between 1 and 65535".into()),
        }
    }
    if ports.is_empty() {
        Err("Enter at least one port".into())
    } else {
        Ok(ports)
    }
}

fn enabled_by_default() -> bool {
    true
}

/// Une règle nommée.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Nom affiché (donnée, plus un commentaire Nix : §4.5).
    pub name: String,
    /// Protocole.
    pub protocol: Protocol,
    /// Ports.
    pub ports: PortSpec,
    /// Règle active ? Une règle désactivée reste dans `settings.json` mais
    /// n'est pas écrite dans le Nix.
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
}

impl Rule {
    /// Règle active.
    pub fn new(name: impl Into<String>, protocol: Protocol, ports: PortSpec) -> Self {
        Rule {
            name: name.into(),
            protocol,
            ports,
            enabled: true,
        }
    }

    /// Libellé de liste (« SSH (TCP 22) »).
    pub fn label(&self) -> String {
        format!(
            "{} ({} {})",
            self.name,
            self.protocol.label(),
            self.ports.display()
        )
    }

    /// Même protocole et mêmes ports (le nom et l'état ne comptent pas).
    pub fn same_target(&self, other: &Rule) -> bool {
        self.protocol == other.protocol && self.ports.normalized() == other.ports.normalized()
    }
}

/// Taille maximale d'un fichier lu (1 Mio) : au-delà, le panneau est
/// `Degraded` sans l'analyser.
pub const MAX_FILE_SIZE: usize = 1024 * 1024;
/// Nombre de lignes d'un détail affiché, au plus.
pub const EXCERPT_LINES: usize = 12;
/// Nombre de caractères d'un détail affiché, au plus.
pub const EXCERPT_CHARS: usize = 1200;

/// Début d'un texte lu dans un fichier, pour un détail affiché : quelques
/// lignes, bornées, sans caractère de contrôle autre que le retour à la ligne
/// (jamais d'octet NUL dans une chaîne destinée à l'interface).
pub fn excerpt(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let joined = lines
        .iter()
        .take(EXCERPT_LINES)
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let mut truncated = lines.len() > EXCERPT_LINES;
    let mut out = String::new();
    for (count, c) in joined.chars().enumerate() {
        if count == EXCERPT_CHARS {
            truncated = true;
            break;
        }
        out.push(if c.is_control() && c != '\n' {
            '\u{fffd}'
        } else {
            c
        });
    }
    if truncated {
        out.push_str("\n[...]");
    }
    out
}

/// Valeur lue dans un fichier, pour un message : échappée et tronquée.
pub fn printable(value: &str) -> String {
    let shown: String = value.chars().take(40).collect();
    let more = if shown.len() < value.len() { "..." } else { "" };
    format!("{shown:?}{more}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_round_trip() {
        for spec in [
            PortSpec::Single(22),
            PortSpec::Range(1714, 1764),
            PortSpec::Multiple(vec![80, 443]),
        ] {
            assert_eq!(PortSpec::parse_key(&spec.key()), Some(spec));
        }
        assert_eq!(PortSpec::parse_key("x"), None);
        assert_eq!(PortSpec::parse_key("1-"), None);
    }

    #[test]
    fn list_parsing() {
        assert_eq!(parse_port_list("80, 443 8080"), Ok(vec![80, 443, 8080]));
        assert!(parse_port_list("").is_err());
        assert!(parse_port_list("0").is_err());
        assert!(parse_port_list("65536").is_err());
        assert!(parse_port_list("a").is_err());
        assert_eq!(
            PortSpec::from_list(&[80, 80]),
            Some(PortSpec::Single(80)),
            "doublons retirés"
        );
    }

    #[test]
    fn bounds() {
        assert!(PortSpec::Single(0).check().is_err());
        assert!(PortSpec::Range(10, 10).check().is_err());
        assert!(PortSpec::Range(10, 11).check().is_ok());
        assert!(PortSpec::Multiple(vec![]).check().is_err());
    }

    #[test]
    fn same_target_ignores_order_and_name() {
        let a = Rule::new("A", Protocol::Tcp, PortSpec::Multiple(vec![443, 80]));
        let b = Rule::new("B", Protocol::Tcp, PortSpec::Multiple(vec![80, 443]));
        assert!(a.same_target(&b));
        let c = Rule::new("B", Protocol::Both, PortSpec::Multiple(vec![80, 443]));
        assert!(!a.same_target(&c));
    }
}
