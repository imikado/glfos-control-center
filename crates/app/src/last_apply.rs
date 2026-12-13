//! Résultat de la dernière application, écrit par le helper dans
//! `/var/lib/glfos-control-center/last-apply.json` et affiché au lancement
//! (spec §5.8 : interface fermée pendant la reconstruction).
//!
//! Le format est celui de `glfos_core::entity::LastApply` (`docs/protocol/state.md`).
//! Un fichier illisible est signalé, jamais ignoré en silence.

pub use glfos_core::entity::LastApply;

/// Lit le contenu de `last-apply.json`.
pub fn parse(bytes: &[u8]) -> Result<LastApply, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

/// Empreinte courte du contenu, pour ne montrer un résultat qu'une fois.
pub fn content_key(bytes: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_panel_api::ResultStatus;

    #[test]
    fn helper_format() {
        let json = br#"{"version":1,"command":"apply","finished":1700000000,"status":"failure","reboot_required":false,"reason":"rebuild_failed","message":"boom","exit_code":4,"panels":["demo"],"warnings":[]}"#;
        let l = parse(json).unwrap();
        assert_eq!(l.status, ResultStatus::Failure);
        assert_eq!(l.finished, 1_700_000_000);
        assert_eq!(l.message.as_deref(), Some("boom"));
        assert_eq!(parse(&serde_json::to_vec(&l).unwrap()).unwrap(), l);
    }

    #[test]
    fn invalid_files_are_errors() {
        assert!(parse(b"not json").is_err());
        assert!(parse(b"[]").is_err());
        assert!(parse(br#"{"reason":"x"}"#).is_err());
        // L'ancien champ `finished_at` n'existe plus.
        assert!(parse(br#"{"status":"success","finished_at":1}"#).is_err());
    }

    #[test]
    fn content_key_is_stable() {
        assert_eq!(content_key(b"a"), content_key(b"a"));
        assert_ne!(content_key(b"a"), content_key(b"b"));
    }
}
