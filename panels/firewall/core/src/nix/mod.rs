//! `settings.json` ↔ `firewall.nix` : générateur et lecteur (§4.5).
//!
//! - ce fichier : le Nix généré, le format de `settings.json` ;
//! - [`reader`] : lecture d'un `firewall.nix` par l'arbre syntaxique (reprise
//!   des modifications à la main, migration « version 0 » depuis
//!   nix-firewall-mngt) et reconstitution des règles nommées.

pub mod reader;

use glfos_nix::{AttrSet, Expr, Header, NixFile};

use crate::shared::Rule;
use crate::{Features, DESCRIPTOR};
use reader::Effective;

/// Module généré, dans `customConfig/GLF-Apps/firewall/`.
pub const NIX_FILE: &str = "firewall.nix";
/// Fichier de données, à côté.
pub const SETTINGS_FILE: &str = "settings.json";

/// Sections de `settings.json`, une par fonctionnalité (§4.8).
pub type Sections = serde_json::Map<String, serde_json::Value>;

/// Contenu de `settings.json` (§4.5).
pub type SettingsFile = glfos_nix::SettingsFile<Sections>;

/// `settings.json` illisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// JSON invalide ou structure inconnue.
    Unreadable(String),
    /// Écrit par une version plus récente : jamais réécrit dans un format
    /// ancien (§4.5).
    FutureVersion(u32),
}

impl From<glfos_nix::SettingsError> for SettingsError {
    fn from(e: glfos_nix::SettingsError) -> Self {
        match e {
            glfos_nix::SettingsError::FutureVersion { found, .. } => {
                SettingsError::FutureVersion(found)
            }
            other => SettingsError::Unreadable(other.to_string()),
        }
    }
}

/// État du pare-feu tel que le décrivent les fonctionnalités.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// Pare-feu activé.
    pub enable: bool,
    /// Règles, désactivées comprises.
    pub rules: Vec<Rule>,
    /// Interfaces de confiance.
    pub trusted: Vec<String>,
}

impl Model {
    /// Modèle courant des fonctionnalités (`None` : panneau non chargé).
    pub fn from_features(features: &Features) -> Option<Model> {
        let settings = features.rules.settings()?;
        Some(Model {
            enable: settings.enable,
            rules: settings.items.clone(),
            trusted: features.interfaces.trusted().to_vec(),
        })
    }

    /// Ce que le modèle ouvre réellement : règles actives seulement.
    pub fn effective(&self) -> Effective {
        let mut e = Effective {
            enable: self.enable,
            trusted: self.trusted.clone(),
            ..Effective::default()
        };
        for rule in self.rules.iter().filter(|r| r.enabled) {
            for (tcp, ports, ranges) in [
                (true, &mut e.tcp, &mut e.tcp_ranges),
                (false, &mut e.udp, &mut e.udp_ranges),
            ] {
                let wanted = if tcp {
                    rule.protocol.has_tcp()
                } else {
                    rule.protocol.has_udp()
                };
                if !wanted {
                    continue;
                }
                ports.extend(rule.ports.singles());
                ranges.extend(rule.ports.range());
            }
        }
        e.canonical()
    }

    /// Sections de `settings.json` pour ce modèle (reprise depuis un `.nix` :
    /// les presets présents sont reconnus par leurs ports).
    pub fn sections(&self) -> Sections {
        let mut sections = Sections::new();
        let json = |value: Result<serde_json::Value, _>| value.unwrap_or(serde_json::Value::Null);
        sections.insert(
            crate::rules::SECTION.into(),
            json(serde_json::to_value(crate::rules::domain::RulesSettings {
                enable: self.enable,
                items: self.rules.clone(),
            })),
        );
        sections.insert(
            crate::presets::SECTION.into(),
            json(serde_json::to_value(crate::presets::PresetsSettings {
                applied: crate::presets::domain::recognize(&self.rules),
            })),
        );
        sections.insert(
            crate::interfaces::SECTION.into(),
            json(serde_json::to_value(
                crate::interfaces::domain::InterfacesSettings {
                    trusted: self.trusted.clone(),
                },
            )),
        );
        sections
    }
}

fn int_list(ports: &[u16]) -> Expr {
    Expr::list(ports.iter().copied())
}

fn range_list(ranges: &[(u16, u16)]) -> Expr {
    Expr::list(
        ranges
            .iter()
            .map(|(from, to)| Expr::Attrs(AttrSet::new().with("from", *from).with("to", *to))),
    )
}

/// Génère `firewall.nix` pour un état : sortie déterministe (ports triés et
/// sans doublon, règles désactivées non écrites), valeurs échappées.
pub fn render(effective: &Effective) -> String {
    let e = effective.canonical();
    let mut body = AttrSet::new();
    let mut put = |key: &str, value: Expr| {
        body.insert_path(&["networking", "firewall", key], value);
    };
    put("enable", Expr::Bool(e.enable));
    put("allowedTCPPorts", int_list(&e.tcp));
    put("allowedUDPPorts", int_list(&e.udp));
    put("allowedTCPPortRanges", range_list(&e.tcp_ranges));
    put("allowedUDPPortRanges", range_list(&e.udp_ranges));
    put(
        "trustedInterfaces",
        Expr::list(e.trusted.iter().map(|t| Expr::string(t.as_str()))),
    );
    NixFile::module(&[], body)
        .with_header(Header::new(DESCRIPTOR.id, DESCRIPTOR.data_version))
        .render()
        // Invariant : les clés sont des identifiants fixes, les noms
        // d'interface sont validés (sans caractère de contrôle) ; le
        // constructeur ne peut pas échouer.
        .unwrap_or_default()
}

/// Génère `firewall.nix` d'après les fonctionnalités chargées.
pub fn generate_nix(features: &Features) -> String {
    let model = Model::from_features(features).unwrap_or(Model {
        enable: true,
        rules: Vec::new(),
        trusted: Vec::new(),
    });
    render(&model.effective())
}

/// Produit `settings.json` pour l'état courant et le `.nix` qui en est généré.
pub fn encode_settings(features: &Features, nix: &str) -> Result<String, String> {
    let mut sections = Sections::new();
    for feature in features.all() {
        sections.insert(feature.name().to_owned(), feature.save()?);
    }
    let mut file = SettingsFile::new(DESCRIPTOR.id, DESCRIPTOR.data_version, sections);
    file.record(NIX_FILE, nix.as_bytes());
    Ok(file.encode())
}

/// Relit `settings.json`, en vérifiant la version avant la structure.
pub fn decode_settings(bytes: &[u8]) -> Result<SettingsFile, SettingsError> {
    Ok(SettingsFile::decode(
        bytes,
        DESCRIPTOR.id,
        DESCRIPTOR.data_version,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::{PortSpec, Protocol};
    use crate::Feature;

    fn features_with(rules: Vec<Rule>, trusted: &[&str]) -> Features {
        let mut f = Features::default();
        f.rules
            .load(Some(&serde_json::json!({ "enable": true, "items": rules })))
            .unwrap();
        f.presets.load(None).unwrap();
        f.interfaces
            .load(Some(&serde_json::json!({ "trusted": trusted })))
            .unwrap();
        f
    }

    #[test]
    fn generation_is_deterministic_with_header() {
        let features = features_with(
            vec![
                Rule::new("SSH", Protocol::Tcp, PortSpec::Single(22)),
                Rule::new("Web", Protocol::Both, PortSpec::Multiple(vec![443, 80])),
                Rule::new("Steam", Protocol::Both, PortSpec::Range(27015, 27030)),
            ],
            &["docker0"],
        );
        let nix = generate_nix(&features);
        assert_eq!(nix, generate_nix(&features));
        assert!(nix.starts_with("# glfos-control-center: panel=firewall version=1\n"));
        assert!(nix.contains("allowedTCPPorts = [ 22 80 443 ];"), "{nix}");
        assert!(nix.contains("allowedUDPPorts = [ 80 443 ];"), "{nix}");
        assert!(
            nix.contains("trustedInterfaces = [ \"docker0\" ];"),
            "{nix}"
        );
        assert!(nix.contains("from = 27015;"), "{nix}");
    }

    #[test]
    fn disabled_rules_are_not_written() {
        let mut off = Rule::new("Off", Protocol::Tcp, PortSpec::Single(9999));
        off.enabled = false;
        let nix = generate_nix(&features_with(vec![off], &[]));
        assert!(!nix.contains("9999"));
    }

    #[test]
    fn settings_round_trip_and_versions() {
        let features = features_with(vec![], &[]);
        let json = encode_settings(&features, "x").unwrap();
        let file = decode_settings(json.as_bytes()).unwrap();
        assert_eq!(
            file.check(NIX_FILE, Some(b"x")),
            glfos_nix::FingerprintCheck::Unchanged
        );
        assert_eq!(
            file.check(NIX_FILE, Some(b"y")),
            glfos_nix::FingerprintCheck::Modified
        );
        let future = json.replace("\"data_version\": 1", "\"data_version\": 9");
        assert_eq!(
            decode_settings(future.as_bytes()),
            Err(SettingsError::FutureVersion(9))
        );
        let other = json.replace("\"panel\": \"firewall\"", "\"panel\": \"other\"");
        assert!(matches!(
            decode_settings(other.as_bytes()),
            Err(SettingsError::Unreadable(_))
        ));
    }
}
