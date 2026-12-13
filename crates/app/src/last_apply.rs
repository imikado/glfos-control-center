//! Résultat de la dernière application, écrit par le helper dans
//! `/var/lib/glfos-control-center/last-apply.json` et affiché au lancement
//! (spec §5.8 : interface fermée pendant la reconstruction).
//!
//! Le format exact appartient au helper (IMPL-03, `REQ-IMPL-04-001`) : la
//! lecture est tolérante et ne retient que des champs simples. Un fichier
//! illisible est signalé, jamais ignoré en silence.

use serde_json::Value;

/// Ce que l'interface affiche de la dernière application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastApply {
    /// `success`, `failure`, `refused`, `interrupted`…
    pub status: String,
    /// Fin (secondes Unix), si connue.
    pub finished_at: Option<u64>,
    /// Code stable de la raison.
    pub reason: Option<String>,
    /// Message en anglais.
    pub message: Option<String>,
    /// Redémarrage nécessaire.
    pub reboot_required: bool,
}

impl LastApply {
    /// Vrai si la dernière application a réussi.
    pub fn succeeded(&self) -> bool {
        self.status == "success"
    }
}

fn string(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .map(str::to_owned)
}

fn time(v: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter().find_map(|k| match v.get(*k)? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    })
}

/// Lit le contenu de `last-apply.json`.
pub fn parse(bytes: &[u8]) -> Result<LastApply, String> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if !value.is_object() {
        return Err("expected a JSON object".into());
    }
    // Forme possible : le dernier événement `result` imbriqué.
    let result = value
        .get("result")
        .filter(|r| r.is_object())
        .unwrap_or(&value);
    let status = string(result, &["status"]).ok_or("missing status")?;
    Ok(LastApply {
        status,
        finished_at: time(&value, &["finished_at", "finished", "timestamp", "time"]),
        reason: string(result, &["reason"]),
        message: string(result, &["message"]),
        reboot_required: result
            .get("reboot_required")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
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

    #[test]
    fn flat_and_nested_shapes() {
        let flat = br#"{"status":"failure","reason":"rebuild_failed","message":"boom","finished_at":1700000000}"#;
        let l = parse(flat).unwrap();
        assert_eq!(l.status, "failure");
        assert!(!l.succeeded());
        assert_eq!(l.finished_at, Some(1_700_000_000));
        assert_eq!(l.message.as_deref(), Some("boom"));
        let nested =
            br#"{"finished":"1700000001","result":{"status":"success","reboot_required":true}}"#;
        let l = parse(nested).unwrap();
        assert!(l.succeeded() && l.reboot_required);
        assert_eq!(l.finished_at, Some(1_700_000_001));
    }

    #[test]
    fn invalid_files_are_errors() {
        assert!(parse(b"not json").is_err());
        assert!(parse(b"[]").is_err());
        assert!(parse(br#"{"reason":"x"}"#).is_err());
    }

    #[test]
    fn content_key_is_stable() {
        assert_eq!(content_key(b"a"), content_key(b"a"));
        assert_ne!(content_key(b"a"), content_key(b"b"));
    }
}
