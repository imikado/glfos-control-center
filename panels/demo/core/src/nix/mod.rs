//! `settings.json` ↔ `demo.nix` : générateur et lecteur (§4.5).
//!
//! Comme les vrais panneaux : le constructeur typé, l'arbre syntaxique et le
//! format commun de `settings.json` viennent de `glfos-nix`. Ce module ne
//! garde que ce qui est propre au panneau (chemin de l'attribut, sections).

use glfos_nix::syntax::{bindings, literal};
use glfos_nix::{AttrSet, Header, Literal, NixDocument, NixFile};
use serde::{Deserialize, Serialize};

use crate::message::domain::DemoSettings;
use crate::DESCRIPTOR;

/// Nom du module généré (dans `customConfig/GLF-Apps/demo/`).
pub const NIX_FILE: &str = "demo.nix";
/// Nom du fichier de données.
pub const SETTINGS_FILE: &str = "settings.json";

/// Chemin de l'attribut généré (`environment.etc."glfos-demo.txt".text`).
const ATTR: [&str; 4] = ["environment", "etc", "glfos-demo.txt", "text"];

/// Génère `demo.nix` : sortie déterministe, valeurs échappées.
pub fn generate_nix(settings: &DemoSettings) -> String {
    let mut body = AttrSet::new();
    if settings.enabled {
        // Un octet nul est impossible en Nix : il est retiré plutôt que de
        // faire échouer la génération.
        let message = settings.message.replace('\0', "");
        body.insert_path(&ATTR, glfos_nix::Expr::string(message));
    }
    NixFile::module(&[], body)
        .with_header(Header::new(DESCRIPTOR.id, DESCRIPTOR.data_version))
        .render()
        // Invariant : le chemin est valide et l'octet nul a été retiré, le
        // constructeur ne peut pas échouer.
        .unwrap_or_default()
}

/// Relit un `demo.nix` (généré, ou modifié à la main en gardant la même
/// structure). `None` : structure non reconnue (le panneau passe en `Degraded`).
pub fn read_nix(source: &str) -> Option<DemoSettings> {
    let doc = NixDocument::parse(source).ok()?;
    let body = doc.module_body().ok()?;
    let found = bindings(&body);
    match found.as_slice() {
        [] => Some(DemoSettings {
            enabled: false,
            message: DemoSettings::default().message,
        }),
        [only] if !only.dynamic && only.is(&ATTR) => match literal(&only.value)? {
            Literal::String(message) => Some(DemoSettings {
                enabled: true,
                message,
            }),
            _ => None,
        },
        _ => None,
    }
}

/// Sections de `settings` : une par fonctionnalité (§4.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sections {
    /// Fonctionnalité `message`.
    pub message: DemoSettings,
}

/// Contenu de `settings.json` (§4.5).
pub type SettingsFile = glfos_nix::SettingsFile<Sections>;

/// `settings.json` illisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// JSON invalide ou structure inconnue.
    Unreadable(String),
    /// Écrit par une version plus récente : jamais réécrit dans un format
    /// ancien (§4.5, retour arrière).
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

/// Produit `settings.json` pour des réglages et le `.nix` qui en est généré.
pub fn encode_settings(settings: &DemoSettings, nix: &str) -> String {
    let mut file = SettingsFile::new(
        DESCRIPTOR.id,
        DESCRIPTOR.data_version,
        Sections {
            message: settings.clone(),
        },
    );
    file.record(NIX_FILE, nix.as_bytes());
    file.encode()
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
    use glfos_nix::fingerprint::Fingerprint;

    use super::*;

    fn s(enabled: bool, message: &str) -> DemoSettings {
        DemoSettings {
            enabled,
            message: message.into(),
        }
    }

    #[test]
    fn generate_then_read_gives_same_data() {
        for settings in [
            s(true, "Hello"),
            s(true, "quote \" back\\slash ${interp} $x é"),
            s(true, "tab\tnew\nline"),
        ] {
            let nix = generate_nix(&settings);
            assert_eq!(read_nix(&nix), Some(settings));
        }
        let off = read_nix(&generate_nix(&s(false, "ignored"))).unwrap();
        assert!(!off.enabled);
    }

    #[test]
    fn generation_is_deterministic_and_escaped() {
        let settings = s(true, "${builtins.abort \"x\"}");
        assert_eq!(generate_nix(&settings), generate_nix(&settings));
        assert!(generate_nix(&settings).contains("\\${builtins.abort \\\"x\\\"}"));
    }

    #[test]
    fn manual_edits() {
        let edited =
            "{ ... }:\n{\n    environment.etc.\"glfos-demo.txt\".text   =  \"Edited\" ;\n}\n";
        assert_eq!(read_nix(edited), Some(s(true, "Edited")));
        let unknown = "{ ... }:\n{\n  networking.firewall.enable = false;\n}\n";
        assert_eq!(read_nix(unknown), None);
        let interpolation =
            "{ ... }:\n{\n  environment.etc.\"glfos-demo.txt\".text = \"${x}\";\n}\n";
        assert_eq!(read_nix(interpolation), None);
    }

    #[test]
    fn settings_round_trip_and_versions() {
        let settings = s(true, "Hello");
        let nix = generate_nix(&settings);
        let json = encode_settings(&settings, &nix);
        let file = decode_settings(json.as_bytes()).unwrap();
        assert_eq!(file.settings.message, settings);
        assert_eq!(
            file.generated[NIX_FILE].sha256,
            Fingerprint::of(nix.as_bytes())
        );
        let future = json.replace("\"data_version\": 1", "\"data_version\": 9");
        assert_eq!(
            decode_settings(future.as_bytes()),
            Err(SettingsError::FutureVersion(9))
        );
        assert!(matches!(
            decode_settings(b"{"),
            Err(SettingsError::Unreadable(_))
        ));
    }
}
