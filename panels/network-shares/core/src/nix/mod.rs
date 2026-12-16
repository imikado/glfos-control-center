//! `settings.json` ↔ `samba.nix` + `samba-server.nix` : générateur (§4.5).
//! La relecture des `.nix` est dans `remote::infrastructure::read` et
//! `local::infrastructure::read`.

use glfos_nix::{AttrSet, Header, NixFile};

use crate::local::infrastructure::add_server;
use crate::remote::infrastructure::add_file_systems;
use crate::requirements::infrastructure::add_client_prerequisites;
use crate::{Features, DESCRIPTOR};

pub use crate::shared::{CLIENT_FILE, SERVER_FILE};

/// Fichier de données, à côté.
pub const SETTINGS_FILE: &str = "settings.json";

/// Sections de `settings.json`, une par fonctionnalité à état (§4.8).
pub type Sections = serde_json::Map<String, serde_json::Value>;

/// Contenu de `settings.json` (§4.5).
pub type SettingsFile = glfos_nix::SettingsFile<Sections>;

/// `settings.json` illisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// JSON invalide ou structure inconnue.
    Unreadable(String),
    /// Écrit par une version plus récente : jamais réécrit dans un format ancien.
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

fn render(body: AttrSet) -> Result<String, String> {
    NixFile::module(&["lib", "pkgs"], body)
        .with_header(Header::new(DESCRIPTOR.id, DESCRIPTOR.data_version))
        .render()
        // Jamais de fichier vide en cas d'échec (BUG-QA-03-007).
        .map_err(|e| format!("cannot generate the Nix file: {e}"))
}

/// Génère `samba.nix` (prérequis + montages) et, s'il y a des partages
/// locaux, `samba-server.nix`. Sortie déterministe.
pub fn generate_nix(features: &Features) -> Result<(String, Option<String>), String> {
    let mut client = AttrSet::new();
    add_client_prerequisites(&mut client);
    add_file_systems(&mut client, features.remote.items());
    let locals = features.local.items();
    let server = (!locals.is_empty()).then(|| {
        let mut body = AttrSet::new();
        add_server(&mut body, locals);
        render(body)
    });
    Ok((render(client)?, server.transpose()?))
}

/// Produit `settings.json` pour l'état courant et les `.nix` qui en sont générés.
pub fn encode_settings(
    features: &Features,
    client: &str,
    server: Option<&str>,
) -> Result<String, String> {
    let mut sections = Sections::new();
    for feature in features.all() {
        sections.insert(feature.name().to_owned(), feature.save()?);
    }
    let mut file = SettingsFile::new(DESCRIPTOR.id, DESCRIPTOR.data_version, sections);
    file.record(CLIENT_FILE, client.as_bytes());
    if let Some(server) = server {
        file.record(SERVER_FILE, server.as_bytes());
    }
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
    use crate::local::domain::{Access, LocalShare};
    use crate::remote::domain::RemoteShare;

    #[test]
    fn generation_is_deterministic_and_has_the_prerequisites() {
        let mut features = Features::default();
        features
            .remote
            .replace_loaded(vec![RemoteShare::new("/media/a", "a", "//h/s")]);
        let (client, server) = generate_nix(&features).unwrap();
        assert_eq!(client, generate_nix(&features).unwrap().0);
        assert!(client.starts_with("# glfos-control-center: panel=network-shares version=1\n"));
        assert!(client.contains("cifs-utils"));
        assert!(client.contains("fileSystems.\"/media/a\""), "{client}");
        assert!(server.is_none());
        features
            .local
            .replace_loaded(vec![LocalShare::new("Pub", "/srv", Access::Guest)]);
        assert!(generate_nix(&features)
            .unwrap()
            .1
            .unwrap()
            .contains("services.samba"));
    }

    #[test]
    fn settings_round_trip_and_versions() {
        let features = Features::default();
        let json = encode_settings(&features, "c", Some("s")).unwrap();
        let file = decode_settings(json.as_bytes()).unwrap();
        assert_eq!(
            file.check(CLIENT_FILE, Some(b"c")),
            glfos_nix::FingerprintCheck::Unchanged
        );
        assert_eq!(
            file.check(SERVER_FILE, Some(b"x")),
            glfos_nix::FingerprintCheck::Modified
        );
        let future = json.replace("\"data_version\": 1", "\"data_version\": 9");
        assert_eq!(
            decode_settings(future.as_bytes()),
            Err(SettingsError::FutureVersion(9))
        );
    }
}

#[cfg(test)]
mod regressions {
    use super::*;
    use crate::remote::domain::{problems, RemoteShare};

    /// BUG-QA-03-007 : une option invalide est signalée et la génération ne
    /// renvoie jamais un fichier vide en silence.
    #[test]
    fn invalid_extra_options_are_reported_and_never_give_an_empty_file() {
        for bad in ["a\0b", "uid=0,suid", "a\nb", " "] {
            let mut share = RemoteShare::new("/media/a", "a", "//h/s");
            share.extra_options = vec![bad.to_owned()];
            assert!(!problems(&share).is_empty(), "{bad:?}");
        }
        let mut features = Features::default();
        let mut share = RemoteShare::new("/media/a", "a", "//h/s");
        share.extra_options = vec!["a\0b".to_owned()];
        features.remote.replace_loaded(vec![share]);
        assert!(generate_nix(&features).is_err());
    }
}
