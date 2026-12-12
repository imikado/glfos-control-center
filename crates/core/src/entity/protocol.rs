//! Protocole interface ↔ helper, version 1 (spec §5.1 à §5.3, §8.8).
//!
//! Description de référence, avec exemples valides et invalides :
//! `docs/protocol/README.md`.
//!
//! **Entrée standard du helper** (aucun fichier temporaire, aucun argument
//! sensible, §5.2) :
//!
//! ```text
//! {"protocol":1,"command":"apply","plan":{…}}\n      ← ligne 1 : ApplyRequest
//! {"id":"samba:bob","value":"…"}\n                   ← lignes suivantes : un secret par ligne
//! …                                                  ← fin de l'entrée (EOF)
//! ```
//!
//! **Sortie standard** : événements JSON Lines ([`Event`](glfos_panel_api::Event)).
//! **Code de sortie** : [`HelperExit`].

use std::collections::BTreeSet;

use glfos_panel_api::{Secret, SecretId, SecretStore};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::plan::{ApplyPlan, PlanError, PlanLimits};

/// Version du protocole interface ↔ helper. Un helper et une interface de
/// versions différentes refusent de travailler ensemble (§8.8) : code
/// [`HelperExit::ProtocolMismatch`].
pub const PROTOCOL_VERSION: u32 = 1;

/// Sous-commande du helper, répétée dans la requête (le helper vérifie
/// qu'elles concordent).
///
/// Ligne de commande : `glfos-control-center-helper <apply|immediate> [--dry-run]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperCommand {
    /// Application différée : transaction, reconstruction, actions (§5.1).
    Apply,
    /// Actions immédiates, sans fichier ni reconstruction (§5.6).
    Immediate,
}

impl HelperCommand {
    /// Nom de la sous-commande en ligne de commande.
    pub fn as_str(self) -> &'static str {
        match self {
            HelperCommand::Apply => "apply",
            HelperCommand::Immediate => "immediate",
        }
    }
}

/// Première ligne de l'entrée standard du helper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    /// Version du protocole ([`PROTOCOL_VERSION`]).
    pub protocol: u32,
    /// Sous-commande attendue.
    pub command: HelperCommand,
    /// Plan à appliquer.
    pub plan: ApplyPlan,
}

impl ApplyRequest {
    /// Requête à la version courante du protocole.
    pub fn new(command: HelperCommand, plan: ApplyPlan) -> Self {
        ApplyRequest {
            protocol: PROTOCOL_VERSION,
            command,
            plan,
        }
    }

    /// Vérifie la version, la forme du plan et, pour une action immédiate,
    /// l'absence de fichiers et de reconstruction (§5.6).
    pub fn check(&self, limits: &PlanLimits) -> Result<(), ProtocolError> {
        if self.protocol != PROTOCOL_VERSION {
            return Err(ProtocolError::VersionMismatch {
                expected: PROTOCOL_VERSION,
                found: u64::from(self.protocol),
            });
        }
        self.plan.check_shape(limits)?;
        if self.command == HelperCommand::Immediate
            && (self.plan.file_op_count() > 0
                || self.plan.rebuild != glfos_panel_api::RebuildMode::None)
        {
            return Err(ProtocolError::Plan(PlanError::NotImmediate));
        }
        Ok(())
    }
}

/// Un secret sur l'entrée standard : `{"id":"…","value":"…"}`, une ligne
/// chacun. La valeur est effacée de la mémoire à la libération.
#[derive(Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct SecretRecord {
    /// Identifiant (doit figurer dans `plan.secrets`).
    pub id: String,
    /// Valeur en clair (UTF-8).
    pub value: String,
}

impl std::fmt::Debug for SecretRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretRecord")
            .field("id", &self.id)
            .field("value", &"[REDACTED]")
            .finish()
    }
}

#[derive(Serialize)]
struct SecretRecordRef<'a> {
    id: &'a str,
    value: &'a str,
}

/// Code de sortie du helper (`docs/protocol/exit-codes.md`).
///
/// Les codes `126` et `127` sont réservés à `pkexec` (authentification
/// annulée ou refusée, §5.5) : le helper ne les utilise jamais. Les codes de
/// glf-update (`75`, `76`) ne sont pas relayés tels quels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum HelperExit {
    /// Tout a été appliqué (des avertissements ont pu être émis).
    Success = 0,
    /// Échec après le début des écritures (reconstruction en échec, glf-update
    /// code 1 ou 2…) : fichiers restaurés.
    Failed = 1,
    /// Plan refusé avant toute écriture : forme, liste blanche, Nix invalide,
    /// action refusée par un handler, secret manquant, pré-évaluation en échec.
    Refused = 2,
    /// Un fichier a changé depuis sa lecture (empreinte périmée, §5.8) :
    /// rien n'est écrit, l'interface propose de recharger.
    Conflict = 3,
    /// Version de protocole différente entre interface et helper (§8.8).
    ProtocolMismatch = 4,
    /// Une autre application est déjà en cours (verrou du helper, §5.8).
    Busy = 5,
    /// glf-update a signalé une installation interrompue reprise (code 76) :
    /// relancer l'application.
    RetryNeeded = 6,
    /// glf-update toujours en cours après la limite d'attente (2 h, §5.9) :
    /// rien n'est écrit.
    WaitTimeout = 7,
    /// Une application précédente a été interrompue : reprise ou restauration
    /// à choisir avant toute nouvelle application (§5.8).
    RecoveryNeeded = 8,
    /// Erreur interne du helper (bogue) ; détail dans l'événement `result`.
    Internal = 10,
    /// Ligne de commande invalide (convention `EX_USAGE`).
    Usage = 64,
}

impl HelperExit {
    /// Code numérique.
    pub fn code(self) -> i32 {
        self as i32
    }

    /// Code numérique → variante (`None` pour un code inconnu, dont 126/127
    /// de pkexec, que l'interface traite à part).
    pub fn from_code(code: i32) -> Option<Self> {
        Some(match code {
            0 => HelperExit::Success,
            1 => HelperExit::Failed,
            2 => HelperExit::Refused,
            3 => HelperExit::Conflict,
            4 => HelperExit::ProtocolMismatch,
            5 => HelperExit::Busy,
            6 => HelperExit::RetryNeeded,
            7 => HelperExit::WaitTimeout,
            8 => HelperExit::RecoveryNeeded,
            10 => HelperExit::Internal,
            64 => HelperExit::Usage,
            _ => return None,
        })
    }
}

/// Erreur de lecture de l'entrée du helper.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolError {
    /// Entrée vide.
    #[error("empty input")]
    Empty,
    /// Ligne du plan au-delà de la limite (1 Mio).
    #[error("plan line exceeds {0} bytes")]
    TooLarge(usize),
    /// Version de protocole différente.
    #[error("protocol version mismatch: expected {expected}, found {found}")]
    VersionMismatch {
        /// Version du helper.
        expected: u32,
        /// Version reçue.
        found: u64,
    },
    /// JSON invalide ou champ inconnu (message sans valeur de secret).
    #[error("invalid {what}: {message}")]
    Invalid {
        /// Élément concerné (`plan`, `secret line 2`…).
        what: String,
        /// Message d'erreur.
        message: String,
    },
    /// Plan mal formé.
    #[error(transparent)]
    Plan(#[from] PlanError),
    /// Secret transmis mais non déclaré, ou déclaré mais absent, ou en double.
    #[error("secrets do not match the plan: {0}")]
    Secrets(String),
}

/// Encode l'entrée standard du helper : la requête sur une ligne, puis un
/// secret par ligne. Le tampon renvoyé est effacé à la libération.
pub fn encode_helper_input(
    request: &ApplyRequest,
    secrets: &[Secret],
) -> Result<Zeroizing<Vec<u8>>, ProtocolError> {
    let invalid = |what: &str, e: serde_json::Error| ProtocolError::Invalid {
        what: what.to_owned(),
        message: e.to_string(),
    };
    let secret_bytes: usize = secrets
        .iter()
        .map(|s| s.id().as_str().len() + s.value().expose_secret().len() * 6 + 32)
        .sum();
    let mut out = Zeroizing::new(Vec::with_capacity(4096 + secret_bytes));
    serde_json::to_writer(&mut *out, request).map_err(|e| invalid("plan", e))?;
    out.push(b'\n');
    for secret in secrets {
        let record = SecretRecordRef {
            id: secret.id().as_str(),
            value: secret.value().expose_secret(),
        };
        // L'erreur éventuelle ne contient pas la valeur (types texte seulement).
        serde_json::to_writer(&mut *out, &record).map_err(|e| invalid("secret", e))?;
        out.push(b'\n');
    }
    Ok(out)
}

/// Décode l'entrée standard du helper (fonction pure : le helper lit d'abord
/// l'entrée, dans la limite de taille, puis appelle cette fonction).
///
/// Vérifie, dans l'ordre : taille de la ligne du plan, version du protocole
/// (avant tout autre champ, pour un message clair), forme stricte de la
/// requête ([`ApplyRequest::check`]), secrets (forme, taille, doublons,
/// correspondance exacte avec `plan.secrets`).
pub fn decode_helper_input(
    input: &[u8],
    limits: &PlanLimits,
) -> Result<(ApplyRequest, SecretStore), ProtocolError> {
    let (plan_line, rest) = match input.iter().position(|&b| b == b'\n') {
        Some(i) => (&input[..i], &input[i + 1..]),
        None => (input, &input[input.len()..]),
    };
    if plan_line.len() > limits.max_plan_bytes {
        return Err(ProtocolError::TooLarge(limits.max_plan_bytes));
    }
    if plan_line.iter().all(u8::is_ascii_whitespace) {
        return Err(ProtocolError::Empty);
    }
    let value: serde_json::Value =
        serde_json::from_slice(plan_line).map_err(|e| ProtocolError::Invalid {
            what: "plan".into(),
            message: e.to_string(),
        })?;
    match value.get("protocol").and_then(serde_json::Value::as_u64) {
        Some(v) if v == u64::from(PROTOCOL_VERSION) => {}
        Some(found) => {
            return Err(ProtocolError::VersionMismatch {
                expected: PROTOCOL_VERSION,
                found,
            })
        }
        None => {
            return Err(ProtocolError::Invalid {
                what: "plan".into(),
                message: "missing protocol version".into(),
            })
        }
    }
    let request: ApplyRequest =
        serde_json::from_value(value).map_err(|e| ProtocolError::Invalid {
            what: "plan".into(),
            message: e.to_string(),
        })?;
    request.check(limits)?;

    let mut store = SecretStore::new();
    let lines: Vec<&[u8]> = rest.split(|&b| b == b'\n').collect();
    let last = lines.len().saturating_sub(1);
    for (index, line) in lines.into_iter().enumerate() {
        if line.is_empty() && index == last {
            break; // fin de ligne finale
        }
        let what = format!("secret line {}", index + 2);
        if store.len() >= limits.max_secrets {
            return Err(ProtocolError::Secrets("too many secrets".into()));
        }
        // Message d'erreur générique : celui de serde_json pourrait citer
        // un extrait de la valeur.
        let mut record: SecretRecord =
            serde_json::from_slice(line).map_err(|_| ProtocolError::Invalid {
                what: what.clone(),
                message: "expected {\"id\": string, \"value\": string}".into(),
            })?;
        if record.value.len() > limits.max_secret_bytes {
            return Err(ProtocolError::Secrets(format!("{what}: value too long")));
        }
        let id = SecretId::new(record.id.clone())
            .map_err(|e| ProtocolError::Secrets(format!("{what}: {e}")))?;
        let value = SecretString::from(std::mem::take(&mut record.value));
        if !store.insert(Secret::new(id.clone(), value)) {
            return Err(ProtocolError::Secrets(format!("duplicate secret {id}")));
        }
    }

    let declared: BTreeSet<&SecretId> = request.plan.secrets.iter().collect();
    let received: BTreeSet<&SecretId> = store.ids().collect();
    if let Some(missing) = declared.difference(&received).next() {
        return Err(ProtocolError::Secrets(format!("missing secret {missing}")));
    }
    if let Some(extra) = received.difference(&declared).next() {
        return Err(ProtocolError::Secrets(format!("undeclared secret {extra}")));
    }
    Ok((request, store))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::plan::PanelPlan;
    use glfos_panel_api::RebuildMode;

    fn request(secrets: &[&str]) -> ApplyRequest {
        ApplyRequest::new(
            HelperCommand::Apply,
            ApplyPlan {
                rebuild: RebuildMode::Switch,
                wiring: vec![],
                panels: vec![PanelPlan {
                    panel: "demo".into(),
                    data_version: 1,
                    files: vec![],
                    actions: vec![serde_json::json!({"type": "write_marker", "text": "hi"})],
                }],
                secrets: secrets.iter().map(|s| SecretId::new(*s).unwrap()).collect(),
            },
        )
    }

    fn secret(id: &str, value: &str) -> Secret {
        Secret::new(
            SecretId::new(id).unwrap(),
            SecretString::from(value.to_owned()),
        )
    }

    #[test]
    fn round_trip_with_secrets() {
        let req = request(&["demo:pin"]);
        let bytes = encode_helper_input(&req, &[secret("demo:pin", "p\"a\ns s")]).unwrap();
        let (decoded, store) = decode_helper_input(&bytes, &PlanLimits::DEFAULT).unwrap();
        assert_eq!(decoded, req);
        let value = store.get(&SecretId::new("demo:pin").unwrap()).unwrap();
        assert_eq!(value.expose_secret(), "p\"a\ns s");
    }

    #[test]
    fn secrets_must_match_declaration() {
        let req = request(&["demo:pin"]);
        let missing = encode_helper_input(&req, &[]).unwrap();
        assert!(matches!(
            decode_helper_input(&missing, &PlanLimits::DEFAULT),
            Err(ProtocolError::Secrets(_))
        ));
        let extra =
            encode_helper_input(&req, &[secret("demo:pin", "a"), secret("other", "b")]).unwrap();
        assert!(matches!(
            decode_helper_input(&extra, &PlanLimits::DEFAULT),
            Err(ProtocolError::Secrets(_))
        ));
        let dup =
            encode_helper_input(&req, &[secret("demo:pin", "a"), secret("demo:pin", "b")]).unwrap();
        assert!(matches!(
            decode_helper_input(&dup, &PlanLimits::DEFAULT),
            Err(ProtocolError::Secrets(_))
        ));
    }

    #[test]
    fn bad_secret_line_does_not_leak_value() {
        let req = request(&["demo:pin"]);
        let mut bytes = encode_helper_input(&req, &[]).unwrap().to_vec();
        bytes.extend_from_slice(br#"{"id":"demo:pin","value":"hunter2","x":1}"#);
        let err = decode_helper_input(&bytes, &PlanLimits::DEFAULT).unwrap_err();
        assert!(!err.to_string().contains("hunter2"));
    }

    #[test]
    fn version_mismatch_is_reported_first() {
        let line = br#"{"protocol":2,"command":"apply","plan":{"future_field":true}}"#;
        assert_eq!(
            decode_helper_input(line, &PlanLimits::DEFAULT).unwrap_err(),
            ProtocolError::VersionMismatch {
                expected: 1,
                found: 2
            }
        );
    }

    #[test]
    fn size_limit_and_empty_input() {
        let limits = PlanLimits {
            max_plan_bytes: 10,
            ..PlanLimits::DEFAULT
        };
        let bytes = encode_helper_input(&request(&[]), &[]).unwrap();
        assert_eq!(
            decode_helper_input(&bytes, &limits).unwrap_err(),
            ProtocolError::TooLarge(10)
        );
        assert_eq!(
            decode_helper_input(b"", &PlanLimits::DEFAULT).unwrap_err(),
            ProtocolError::Empty
        );
    }

    #[test]
    fn immediate_requests_have_no_files_nor_rebuild() {
        let mut req = request(&[]);
        req.command = HelperCommand::Immediate;
        assert!(matches!(
            req.check(&PlanLimits::DEFAULT),
            Err(ProtocolError::Plan(PlanError::NotImmediate))
        ));
        req.plan.rebuild = RebuildMode::None;
        assert!(req.check(&PlanLimits::DEFAULT).is_ok());
    }

    /// Une requête mise en forme (fichier d'exemple) remise sur une ligne.
    fn one_line(pretty: &str) -> Vec<u8> {
        let value: serde_json::Value = serde_json::from_str(pretty).unwrap();
        let mut line = serde_json::to_vec(&value).unwrap();
        line.push(b'\n');
        line
    }

    macro_rules! example {
        ($name:literal) => {
            include_str!(concat!("../../../../docs/protocol/examples/", $name))
        };
    }

    #[test]
    fn documented_plan_examples() {
        let limits = PlanLimits::DEFAULT;
        let mut valid = one_line(example!("plan-valid.json"));
        valid.extend_from_slice(b"{\"id\":\"demo:pin\",\"value\":\"1234\"}\n");
        let (request, secrets) = decode_helper_input(&valid, &limits).unwrap();
        assert_eq!(request.plan.file_op_count(), 4);
        assert_eq!(secrets.len(), 1);

        let invalid = |name: &str, text: &str| {
            decode_helper_input(&one_line(text), &limits)
                .err()
                .unwrap_or_else(|| panic!("{name} accepted"))
        };
        assert!(matches!(
            invalid("plan-invalid-path", example!("plan-invalid-path.json")),
            ProtocolError::Invalid { .. }
        ));
        assert!(matches!(
            invalid("plan-invalid-field", example!("plan-invalid-field.json")),
            ProtocolError::Invalid { .. }
        ));
        assert!(matches!(
            invalid(
                "plan-invalid-protocol",
                example!("plan-invalid-protocol.json")
            ),
            ProtocolError::VersionMismatch { found: 2, .. }
        ));
        assert!(decode_helper_input(&one_line(example!("immediate-valid.json")), &limits).is_ok());
        assert!(matches!(
            invalid("immediate-invalid", example!("immediate-invalid.json")),
            ProtocolError::Plan(PlanError::NotImmediate)
        ));
    }

    #[test]
    fn documented_stdin_examples() {
        let limits = PlanLimits::DEFAULT;
        let (_, secrets) =
            decode_helper_input(example!("stdin-valid.txt").as_bytes(), &limits).unwrap();
        let pin = secrets.get(&SecretId::new("demo:pin").unwrap()).unwrap();
        assert_eq!(pin.expose_secret(), "correct horse \"battery\" staple");
        assert!(matches!(
            decode_helper_input(example!("stdin-invalid.txt").as_bytes(), &limits),
            Err(ProtocolError::Secrets(_))
        ));
    }

    #[test]
    fn documented_event_examples() {
        use glfos_panel_api::Event;
        let valid: Vec<Event> = example!("events-valid.jsonl")
            .lines()
            .map(|l| Event::from_json_line(l).unwrap_or_else(|e| panic!("{l}: {e}")))
            .collect();
        assert!(matches!(valid.last(), Some(Event::Result { .. })));
        for line in example!("events-invalid.jsonl").lines() {
            assert!(Event::from_json_line(line).is_err(), "{line} accepted");
        }
    }

    #[test]
    fn documented_exit_code_examples() {
        let valid: Vec<i32> = serde_json::from_str(example!("exit-codes-valid.json")).unwrap();
        assert!(valid.iter().all(|c| HelperExit::from_code(*c).is_some()));
        let invalid: Vec<i32> = serde_json::from_str(example!("exit-codes-invalid.json")).unwrap();
        assert!(invalid.iter().all(|c| HelperExit::from_code(*c).is_none()));
    }

    #[test]
    fn exit_codes() {
        for code in [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 64] {
            assert_eq!(
                HelperExit::from_code(code).map(HelperExit::code),
                Some(code)
            );
        }
        assert_eq!(HelperExit::from_code(126), None);
        assert_eq!(HelperExit::from_code(127), None);
    }
}
