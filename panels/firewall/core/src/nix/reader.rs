//! Lecture d'un `firewall.nix` par l'arbre syntaxique (jamais par
//! expression régulière, §4.5) et reconstitution des règles nommées.
//!
//! Deux usages :
//! - reprise d'un `firewall.nix` de `GLF-Apps/firewall/` modifié à la main ;
//! - migration « version 0 » du `customConfig/firewall.nix` de
//!   nix-firewall-mngt, dont les noms de règles sont dans des commentaires
//!   `# nfm:rule:<nom>:<protocole>:<ports>`.
//!
//! Tout ce qui n'est pas reconnu est signalé ([`ReadError`], `foreign`) :
//! l'appelant met le panneau en `Degraded`, jamais en liste vide.

use std::collections::BTreeSet;

use glfos_nix::syntax::{bindings, literal};
use glfos_nix::{Literal, NixDocument};

use crate::presets::domain::catalog;
use crate::shared::{PortSpec, Protocol, Rule};

/// Préfixe des commentaires de noms de l'ancienne application.
const NFM_PREFIX: &str = "# nfm:rule:";

/// Ce qu'ouvre un pare-feu : les options `networking.firewall.*` utiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effective {
    /// `networking.firewall.enable`.
    pub enable: bool,
    /// `allowedTCPPorts`.
    pub tcp: Vec<u16>,
    /// `allowedUDPPorts`.
    pub udp: Vec<u16>,
    /// `allowedTCPPortRanges`.
    pub tcp_ranges: Vec<(u16, u16)>,
    /// `allowedUDPPortRanges`.
    pub udp_ranges: Vec<(u16, u16)>,
    /// `trustedInterfaces`.
    pub trusted: Vec<String>,
}

impl Default for Effective {
    fn default() -> Self {
        Effective {
            enable: true,
            tcp: Vec::new(),
            udp: Vec::new(),
            tcp_ranges: Vec::new(),
            udp_ranges: Vec::new(),
            trusted: Vec::new(),
        }
    }
}

fn sorted<T: Ord + Clone>(items: &[T]) -> Vec<T> {
    items
        .iter()
        .cloned()
        .collect::<BTreeSet<T>>()
        .into_iter()
        .collect()
}

impl Effective {
    /// Forme canonique : ports et plages triés sans doublon, interfaces sans
    /// doublon (ordre gardé). Sert à comparer et à écrire.
    pub fn canonical(&self) -> Effective {
        let mut trusted: Vec<String> = Vec::new();
        for name in &self.trusted {
            if !trusted.contains(name) {
                trusted.push(name.clone());
            }
        }
        Effective {
            enable: self.enable,
            tcp: sorted(&self.tcp),
            udp: sorted(&self.udp),
            tcp_ranges: sorted(&self.tcp_ranges),
            udp_ranges: sorted(&self.udp_ranges),
            trusted,
        }
    }
}

/// Le fichier ne se lit pas du tout.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    /// Erreur de syntaxe Nix.
    #[error("syntax error at line {line}, column {column}: {message}")]
    Syntax {
        /// Ligne (à partir de 1).
        line: usize,
        /// Colonne (à partir de 1).
        column: usize,
        /// Message de l'analyseur.
        message: String,
    },
    /// Le module ne renvoie pas un attrset littéral.
    #[error("the module is not a plain attribute set: {0}")]
    Body(String),
}

/// Résultat de la lecture d'un `firewall.nix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    /// Options reconnues, dans l'ordre du fichier (doublons retirés).
    pub effective: Effective,
    /// Ce qui n'a pas été compris : autres attributs, valeurs non
    /// littérales. Non vide : le fichier ne peut pas être repris sans perte.
    pub foreign: Vec<String>,
    /// Noms de règles lus dans les commentaires `# nfm:rule:`.
    pub names: Vec<NamedRule>,
}

/// Un nom de règle, avec le protocole et les ports qu'il désigne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedRule {
    /// Nom.
    pub name: String,
    /// Protocole.
    pub protocol: Protocol,
    /// Ports.
    pub ports: PortSpec,
}

/// Lit les commentaires `# nfm:rule:<nom>:<proto>:<ports>`. Le nom peut
/// contenir `:` (écart voulu : l'ancienne application le perdait). Une ligne
/// mal formée est ignorée.
pub fn parse_names(source: &str) -> Vec<NamedRule> {
    source
        .lines()
        .filter_map(|line| {
            let rest = line.trim_start().strip_prefix(NFM_PREFIX)?;
            let mut parts = rest.rsplitn(3, ':');
            let ports = PortSpec::parse_key(parts.next()?)?;
            let protocol = match parts.next()? {
                "tcp" => Protocol::Tcp,
                "udp" => Protocol::Udp,
                "both" => Protocol::Both,
                _ => return None,
            };
            let name = parts.next()?.to_owned();
            Some(NamedRule {
                name,
                protocol,
                ports,
            })
        })
        .collect()
}

fn dedup<T: PartialEq + Clone>(items: Vec<T>) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn ports_of(value: &Literal) -> Option<Vec<u16>> {
    value
        .as_list()?
        .iter()
        .map(|item| u16::try_from(item.as_int()?).ok().filter(|p| *p >= 1))
        .collect()
}

fn ranges_of(value: &Literal) -> Option<Vec<(u16, u16)>> {
    value
        .as_list()?
        .iter()
        .map(|item| {
            let from = u16::try_from(item.get("from")?.as_int()?).ok()?;
            let to = u16::try_from(item.get("to")?.as_int()?).ok()?;
            Some((from, to))
        })
        .collect()
}

/// Lit un `firewall.nix`. `Err` : le fichier n'est pas un module attrset
/// analysable. `Ok` avec `foreign` non vide : lu en partie.
pub fn parse(source: &str) -> Result<Parsed, ReadError> {
    let doc = NixDocument::parse(source).map_err(|e| ReadError::Syntax {
        line: e.line,
        column: e.column,
        message: e.message,
    })?;
    let body = doc
        .module_body()
        .map_err(|e| ReadError::Body(e.to_string()))?;
    let mut effective = Effective::default();
    let mut foreign = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for binding in bindings(&body) {
        let name = binding.path.join(".");
        let is_firewall = !binding.dynamic
            && binding.path.len() == 3
            && binding.path[..2] == ["networking", "firewall"];
        if !is_firewall {
            // `networking.firewall = { }` : rien à lire, rien à perdre.
            if binding.is(&["networking", "firewall"])
                && literal(&binding.value) == Some(Literal::AttrSet(Default::default()))
            {
                continue;
            }
            foreign.push(name);
            continue;
        }
        if seen.contains(&name) {
            foreign.push(format!("{name} (defined twice)"));
            continue;
        }
        seen.push(name.clone());
        let value = literal(&binding.value);
        let understood = match (binding.path[2].as_str(), value) {
            ("enable", Some(Literal::Bool(b))) => {
                effective.enable = b;
                true
            }
            ("allowedTCPPorts", Some(v)) => {
                ports_of(&v).map(|p| effective.tcp = dedup(p)).is_some()
            }
            ("allowedUDPPorts", Some(v)) => {
                ports_of(&v).map(|p| effective.udp = dedup(p)).is_some()
            }
            ("allowedTCPPortRanges", Some(v)) => ranges_of(&v)
                .map(|r| effective.tcp_ranges = dedup(r))
                .is_some(),
            ("allowedUDPPortRanges", Some(v)) => ranges_of(&v)
                .map(|r| effective.udp_ranges = dedup(r))
                .is_some(),
            ("trustedInterfaces", Some(v)) => v
                .as_string_list()
                .map(|t| effective.trusted = dedup(t))
                .is_some(),
            _ => false,
        };
        if !understood {
            foreign.push(name);
        }
    }
    Ok(Parsed {
        effective,
        foreign,
        names: parse_names(source),
    })
}

/// Un port ou une plage, côté TCP ou UDP.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Atom {
    Port(u16),
    Range(u16, u16),
}

/// Ce qui reste à nommer : `(tcp ?, atome, déjà pris ?)`.
struct Pool(Vec<(bool, Atom, bool)>);

impl Pool {
    fn new(e: &Effective) -> Pool {
        let mut atoms = Vec::new();
        atoms.extend(e.tcp.iter().map(|p| (true, Atom::Port(*p), false)));
        atoms.extend(e.udp.iter().map(|p| (false, Atom::Port(*p), false)));
        atoms.extend(
            e.tcp_ranges
                .iter()
                .map(|(a, b)| (true, Atom::Range(*a, *b), false)),
        );
        atoms.extend(
            e.udp_ranges
                .iter()
                .map(|(a, b)| (false, Atom::Range(*a, *b), false)),
        );
        Pool(atoms)
    }

    fn find(&self, tcp: bool, atom: &Atom) -> Option<usize> {
        self.0
            .iter()
            .position(|(t, a, used)| *t == tcp && a == atom && !used)
    }

    /// Prend tous les atomes d'une règle (ou aucun) : `true` si trouvés.
    fn claim(&mut self, protocol: Protocol, ports: &PortSpec) -> bool {
        let atoms: Vec<Atom> = match ports {
            PortSpec::Single(p) => vec![Atom::Port(*p)],
            PortSpec::Multiple(list) => list.iter().map(|p| Atom::Port(*p)).collect(),
            PortSpec::Range(a, b) => vec![Atom::Range(*a, *b)],
        };
        let mut found = Vec::new();
        for tcp in [true, false] {
            let wanted = if tcp {
                protocol.has_tcp()
            } else {
                protocol.has_udp()
            };
            if !wanted {
                continue;
            }
            for atom in &atoms {
                match self.find(tcp, atom) {
                    Some(i) if !found.contains(&i) => found.push(i),
                    _ => return false,
                }
            }
        }
        for i in found {
            self.0[i].2 = true;
        }
        true
    }
}

/// Reconstitue les règles nommées d'un pare-feu lu.
///
/// 1. les noms connus (`names`), dans leur ordre : une règle `both` ou à
///    ports multiples est refusionnée, nom gardé ;
/// 2. ce qui reste est comparé au catalogue de presets (un preset prend son
///    nom, y compris TCP+UDP) ;
/// 3. le reste reçoit un nom générique (« TCP 8080 »).
pub fn rebuild_rules(effective: &Effective, names: &[NamedRule]) -> Vec<Rule> {
    let mut pool = Pool::new(effective);
    let mut rules = Vec::new();
    for named in names {
        if pool.claim(named.protocol, &named.ports) {
            rules.push(Rule::new(
                named.name.clone(),
                named.protocol,
                named.ports.clone(),
            ));
        }
    }
    for preset in catalog().all() {
        if pool.claim(preset.protocol, &preset.ports) {
            rules.push(preset.to_rule());
        }
    }
    for (tcp, atom, used) in &pool.0 {
        if *used {
            continue;
        }
        let protocol = if *tcp { Protocol::Tcp } else { Protocol::Udp };
        let ports = match atom {
            Atom::Port(p) => PortSpec::Single(*p),
            Atom::Range(a, b) => PortSpec::Range(*a, *b),
        };
        rules.push(Rule::new(
            format!("{} {}", protocol.label(), ports.key()),
            protocol,
            ports,
        ));
    }
    rules
}

/// Noms tirés de règles existantes (relecture d'un `.nix` modifié à la
/// main : les noms viennent de `settings.json`).
pub fn names_of(rules: &[Rule]) -> Vec<NamedRule> {
    rules
        .iter()
        .filter(|r| r.enabled)
        .map(|r| NamedRule {
            name: r.name.clone(),
            protocol: r.protocol,
            ports: r.ports.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(rules: &[Rule]) -> Vec<&str> {
        rules.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn reads_dotted_and_nested_forms() {
        let dotted = "{ ... }: { networking.firewall.enable = false; networking.firewall.allowedTCPPorts = [ 22 22 80 ]; }";
        let nested =
            "{ ... }: { networking.firewall = { enable = false; allowedTCPPorts = [ 22 80 ]; }; }";
        let a = parse(dotted).unwrap();
        let b = parse(nested).unwrap();
        assert_eq!(a, b);
        assert!(!a.effective.enable);
        assert_eq!(a.effective.tcp, [22, 80]);
        assert!(a.foreign.is_empty());
    }

    #[test]
    fn enable_of_another_service_is_not_the_firewall() {
        let source =
            "{ ... }: { services.openssh.enable = false; networking.firewall.enable = true; }";
        let parsed = parse(source).unwrap();
        assert!(parsed.effective.enable);
        assert_eq!(parsed.foreign, ["services.openssh.enable"]);
    }

    #[test]
    fn unknown_or_computed_values_are_foreign() {
        let source = "{ lib, ... }: { networking.firewall.allowedTCPPorts = lib.mkForce [ 22 ]; networking.firewall.extraCommands = \"\"; }";
        let parsed = parse(source).unwrap();
        assert_eq!(parsed.foreign.len(), 2);
        assert!(parse("{ a = ; }").is_err());
        assert!(matches!(
            parse("{ lib, ... }: lib.mkMerge [ ]"),
            Err(ReadError::Body(_))
        ));
        assert!(parse("{ ... }: { }").unwrap().foreign.is_empty());
    }

    #[test]
    fn name_comments_keep_colons_and_accents() {
        let source = "# nfm:rule:Serveur: web:tcp:8443\n  # nfm:rule:Écran déporté:tcp:5900\n# nfm:rule:bad:xxx:1\n# nfm:rule:Nom:tcp:zz\n";
        let found = parse_names(source);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "Serveur: web");
        assert_eq!(found[1].ports, PortSpec::Single(5900));
    }

    #[test]
    fn rebuild_merges_both_and_multiple_with_their_names() {
        let e = Effective {
            tcp: vec![22, 3000, 3001, 8080],
            udp: vec![7777],
            tcp_ranges: vec![(2456, 2458)],
            udp_ranges: vec![(2456, 2458)],
            ..Effective::default()
        };
        let named = parse_names(
            "# nfm:rule:SSH:tcp:22\n# nfm:rule:Mon serveur:tcp:8080\n# nfm:rule:Jeu LAN:udp:7777\n# nfm:rule:Valheim:both:2456-2458\n# nfm:rule:Multi:tcp:3000,3001\n",
        );
        let rules = rebuild_rules(&e, &named);
        assert_eq!(
            names(&rules),
            ["SSH", "Mon serveur", "Jeu LAN", "Valheim", "Multi"]
        );
        assert_eq!(rules[3].protocol, Protocol::Both);
        assert_eq!(rules[4].ports, PortSpec::Multiple(vec![3000, 3001]));
    }

    #[test]
    fn rebuild_recognises_presets_then_names_the_rest() {
        let e = Effective {
            tcp: vec![22, 80, 139, 443, 445, 8080],
            udp: vec![53],
            tcp_ranges: vec![(1714, 1764)],
            udp_ranges: vec![(1714, 1764), (60000, 61000)],
            ..Effective::default()
        };
        let rules = rebuild_rules(&e, &[]);
        assert_eq!(
            names(&rules),
            [
                "SSH",
                "HTTP / HTTPS",
                "DNS",
                "KDE Connect",
                "Samba (TCP)",
                "TCP 8080",
                "UDP 60000-61000"
            ]
        );
    }

    #[test]
    fn incomplete_both_keeps_the_remaining_half_unnamed_by_the_comment() {
        let e = Effective {
            tcp: vec![3000],
            tcp_ranges: vec![(47984, 47990)],
            ..Effective::default()
        };
        let named =
            parse_names("# nfm:rule:Sunshine:both:47984-47990\n# nfm:rule:Doublon:tcp:3000\n");
        let rules = rebuild_rules(&e, &named);
        assert_eq!(names(&rules), ["Doublon", "TCP 47984-47990"]);
    }

    #[test]
    fn canonical_sorts_and_dedups() {
        let e = Effective {
            tcp: vec![443, 22, 22],
            trusted: vec!["b".into(), "a".into(), "b".into()],
            ..Effective::default()
        };
        let c = e.canonical();
        assert_eq!(c.tcp, [22, 443]);
        assert_eq!(c.trusted, ["b", "a"]);
    }
}

#[cfg(test)]
mod rewrite_tests {
    use super::*;
    use crate::nix::{render, Model};

    /// Formats vus dans le corpus (nix-firewall-mngt, écrits à la main) : la
    /// lecture suivie de la réécriture ouvre les mêmes ports, et la
    /// réécriture est stable. Le corpus complet est couvert par `core/tests/`
    /// (équipe Tests).
    #[test]
    fn legacy_formats_read_and_rewrite_stably() {
        let samples = [
            "# nfm:rule:SSH:tcp:22\n# nfm:rule:Valheim:both:2456-2458\n{ lib, config, pkgs, ... }:\n\n{\n  networking.firewall = {\n    enable = true;\n    allowedTCPPorts = [ 22 3000 ];\n    allowedUDPPorts = [  ];\n    allowedTCPPortRanges = [\n      { from = 2456; to = 2458; }\n    ];\n    allowedUDPPortRanges = [\n      { from = 2456; to = 2458; }\n    ];\n    trustedInterfaces = [ \"virbr0\" ];\n  };\n}\n",
            "{ lib, config, pkgs, ... }:\n{\n  networking.firewall.enable = true;\n  networking.firewall.allowedTCPPorts = [\n    22    # ssh\n    53317 # localsend\n  ];\n  networking.firewall.allowedUDPPortRanges = [ { from = 60000; to = 61000; } ];\n  networking.firewall.trustedInterfaces = [\n    \"virbr0\"\n    \"br0\"\n  ];\n}\n",
            "{ ... }:\n{ networking.firewall = { enable = false; allowedTCPPorts = [ 80 443 8080 ]; allowedUDPPorts = [ 53 ]; }; }\n",
            "{ ... }: { }\n",
        ];
        for source in samples {
            let parsed = parse(source).unwrap();
            assert!(parsed.foreign.is_empty(), "{source}");
            let model = Model {
                enable: parsed.effective.enable,
                rules: rebuild_rules(&parsed.effective, &parsed.names),
                trusted: parsed.effective.trusted.clone(),
            };
            let rewritten = render(&model.effective());
            let again = parse(&rewritten).unwrap();
            assert_eq!(again.effective, parsed.effective.canonical(), "{source}");
            let model2 = Model {
                enable: again.effective.enable,
                rules: rebuild_rules(&again.effective, &parsed.names),
                trusted: again.effective.trusted.clone(),
            };
            assert_eq!(render(&model2.effective()), rewritten, "{source}");
        }
    }
}
