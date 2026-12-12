//! Actions root du panneau de démonstration (§4.3, §4.4) : exemple vivant d'un
//! `PrivilegedHandler`, avec une action après reconstruction, une action
//! immédiate et une action qui utilise un secret.
//!
//! Forme JSON des actions (refus de tout champ inconnu) :
//!
//! ```json
//! {"type":"write_marker","text":"Hello","immediate":false}
//! {"type":"write_secret_digest","secret":"demo:pin"}
//! ```

use std::path::Path;

use glfos_panel_api::secrecy::ExposeSecret;
use glfos_panel_api::{
    ActionError, EventSink, Fingerprint, Phase, PrivilegedAction, PrivilegedHandler, Refusal,
    RootSystem, SecretId, SecretStore,
};
use serde::{Deserialize, Serialize};

use crate::message::domain::validate_message;
use crate::DESCRIPTOR;

/// Dossier des fichiers écrits par les actions (sous l'état du Control Center).
pub const ACTIONS_DIR: &str = "/var/lib/glfos-control-center/demo";
/// Fichier écrit par `write_marker`.
pub const MARKER_FILE: &str = "/var/lib/glfos-control-center/demo/marker";
/// Fichier écrit par `write_secret_digest` (empreinte, jamais le secret).
pub const DIGEST_FILE: &str = "/var/lib/glfos-control-center/demo/pin.sha256";
/// Identifiant du secret utilisé par `write_secret_digest`.
pub const PIN_SECRET: &str = "demo:pin";

/// Action telle que sérialisée dans le plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum DemoAction {
    /// Écrit `text` dans [`MARKER_FILE`].
    WriteMarker {
        /// Texte (mêmes règles que le message du panneau).
        text: String,
        /// Action immédiate (§5.6) plutôt qu'après reconstruction.
        #[serde(default)]
        immediate: bool,
    },
    /// Écrit l'empreinte SHA-256 du secret dans [`DIGEST_FILE`].
    WriteSecretDigest {
        /// Identifiant du secret transmis sur l'entrée standard.
        secret: SecretId,
    },
}

impl DemoAction {
    /// Valeur JSON de l'action, pour `Contribution::actions`.
    pub fn to_value(&self) -> serde_json::Value {
        // Invariant : enum de chaînes et booléens, sérialisation infaillible.
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

/// Handler du panneau de démonstration.
#[derive(Debug, Default, Clone, Copy)]
pub struct DemoHandler;

impl PrivilegedHandler for DemoHandler {
    fn panel_id(&self) -> &'static str {
        DESCRIPTOR.id
    }

    fn parse(
        &self,
        action: &serde_json::Value,
        secrets: &SecretStore,
    ) -> Result<Box<dyn PrivilegedAction>, Refusal> {
        let refuse = |reason: String| Refusal::new(DESCRIPTOR.id, reason);
        let action: DemoAction = serde_json::from_value(action.clone())
            .map_err(|e| refuse(format!("unknown or malformed action: {e}")))?;
        match action {
            DemoAction::WriteMarker { text, immediate } => {
                validate_message(&text).map_err(|e| refuse(e.message))?;
                Ok(Box::new(WriteMarker { text, immediate }))
            }
            DemoAction::WriteSecretDigest { secret } => {
                if secret.as_str() != PIN_SECRET {
                    return Err(refuse(format!("unexpected secret id {secret}")));
                }
                let value = secrets
                    .get(&secret)
                    .ok_or_else(|| refuse(format!("missing secret {secret}")))?;
                // Seule l'empreinte est gardée : le secret n'est pas copié.
                let digest = Fingerprint::of(value.expose_secret().as_bytes());
                Ok(Box::new(WriteSecretDigest { digest }))
            }
        }
    }
}

struct WriteMarker {
    text: String,
    immediate: bool,
}

impl PrivilegedAction for WriteMarker {
    fn describe(&self) -> String {
        format!(
            "Write the demo marker ({} characters)",
            self.text.chars().count()
        )
    }

    fn phase(&self) -> Phase {
        if self.immediate {
            Phase::Immediate
        } else {
            Phase::AfterRebuild
        }
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        log.log(&self.describe());
        sys.create_dir_all(Path::new(ACTIONS_DIR), 0o700)?;
        let mut contents = self.text.clone().into_bytes();
        contents.push(b'\n');
        sys.write_file(Path::new(MARKER_FILE), &contents, 0o644, None)
    }
}

struct WriteSecretDigest {
    digest: Fingerprint,
}

impl PrivilegedAction for WriteSecretDigest {
    fn describe(&self) -> String {
        String::from("Write the digest of the demo PIN")
    }

    fn phase(&self) -> Phase {
        Phase::AfterRebuild
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        log.log(&self.describe());
        sys.create_dir_all(Path::new(ACTIONS_DIR), 0o700)?;
        let contents = format!("{}\n", self.digest);
        sys.write_file(Path::new(DIGEST_FILE), contents.as_bytes(), 0o600, None)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::path::PathBuf;

    use glfos_panel_api::secrecy::SecretString;
    use glfos_panel_api::{CommandOutput, Secret, VecEventSink};

    use super::*;

    #[derive(Default)]
    struct FakeRoot {
        files: RefCell<BTreeMap<PathBuf, (Vec<u8>, u32)>>,
    }

    impl RootSystem for FakeRoot {
        fn dry_run(&self) -> bool {
            false
        }
        fn read_file(&self, path: &Path) -> Result<Option<Vec<u8>>, ActionError> {
            Ok(self.files.borrow().get(path).map(|(c, _)| c.clone()))
        }
        fn write_file(
            &self,
            path: &Path,
            contents: &[u8],
            mode: u32,
            _: Option<(u32, u32)>,
        ) -> Result<(), ActionError> {
            self.files
                .borrow_mut()
                .insert(path.to_path_buf(), (contents.to_vec(), mode));
            Ok(())
        }
        fn remove_file(&self, path: &Path) -> Result<(), ActionError> {
            self.files.borrow_mut().remove(path);
            Ok(())
        }
        fn create_dir_all(&self, _: &Path, _: u32) -> Result<(), ActionError> {
            Ok(())
        }
        fn run(
            &self,
            _: &Path,
            _: &[OsString],
            _: Option<&[u8]>,
        ) -> Result<CommandOutput, ActionError> {
            Err(ActionError::NotImplemented("run"))
        }
        fn resolve(&self, path: &Path) -> PathBuf {
            path.to_path_buf()
        }
    }

    fn pin_store(value: &str) -> SecretStore {
        [Secret::new(
            SecretId::new(PIN_SECRET).unwrap(),
            SecretString::from(value.to_owned()),
        )]
        .into_iter()
        .collect()
    }

    #[test]
    fn marker_action_runs_and_is_idempotent() {
        let action = DemoHandler
            .parse(
                &serde_json::json!({"type": "write_marker", "text": "Hi"}),
                &SecretStore::new(),
            )
            .unwrap();
        assert_eq!(action.phase(), Phase::AfterRebuild);
        let root = FakeRoot::default();
        let mut sink = VecEventSink::default();
        action.run(&root, &mut sink).unwrap();
        action.run(&root, &mut sink).unwrap();
        let files = root.files.borrow();
        assert_eq!(files[Path::new(MARKER_FILE)], (b"Hi\n".to_vec(), 0o644));
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn immediate_marker() {
        let action = DemoHandler
            .parse(
                &serde_json::json!({"type": "write_marker", "text": "Hi", "immediate": true}),
                &SecretStore::new(),
            )
            .unwrap();
        assert_eq!(action.phase(), Phase::Immediate);
    }

    #[test]
    fn secret_digest_never_logs_the_secret() {
        let action = DemoHandler
            .parse(
                &serde_json::json!({"type": "write_secret_digest", "secret": PIN_SECRET}),
                &pin_store("hunter2"),
            )
            .unwrap();
        let root = FakeRoot::default();
        let mut sink = VecEventSink::default();
        action.run(&root, &mut sink).unwrap();
        let (digest, mode) = root.files.borrow()[Path::new(DIGEST_FILE)].clone();
        assert_eq!(mode, 0o600);
        assert_eq!(
            String::from_utf8(digest).unwrap().trim(),
            Fingerprint::of(b"hunter2").as_str()
        );
        let journal = format!("{:?}{}", sink.events, action.describe());
        assert!(!journal.contains("hunter2"));
    }

    #[test]
    fn refusals() {
        let store = SecretStore::new();
        for bad in [
            serde_json::json!({"type": "format_disk", "device": "/dev/sda"}),
            serde_json::json!({"type": "write_marker", "text": "Hi", "path": "/etc/shadow"}),
            serde_json::json!({"type": "write_marker", "text": "a\nb"}),
            serde_json::json!({"type": "write_marker"}),
            serde_json::json!({"type": "write_secret_digest", "secret": PIN_SECRET}),
            serde_json::json!({"type": "write_secret_digest", "secret": "other"}),
            serde_json::json!("write_marker"),
        ] {
            let refusal = DemoHandler.parse(&bad, &store).err();
            assert!(refusal.is_some(), "{bad} accepted");
            assert_eq!(refusal.map(|r| r.panel), Some("demo".to_owned()));
        }
    }
}
