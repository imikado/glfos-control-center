//! Événements JSON Lines émis par le helper sur sa sortie standard (spec §5.3).
//!
//! Une ligne = un objet JSON étiqueté par `"type"`. Description complète,
//! exemples valides et invalides : `docs/protocol/events.md`.
//!
//! ```json
//! {"type":"step","id":"stage","label":"Preparing files"}
//! {"type":"log","stream":"stdout","line":"building the system configuration..."}
//! {"type":"result","status":"success","reboot_required":true,"reason":"boot_mode"}
//! ```

use serde::{Deserialize, Serialize};

/// Flux d'origine d'une ligne de journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogStream {
    /// Sortie standard d'un programme lancé (glf-update, nixos-rebuild…).
    Stdout,
    /// Sortie d'erreur d'un programme lancé.
    Stderr,
    /// Message du helper lui-même ou d'une action de panneau.
    Helper,
}

/// Raison d'une attente (événement `waiting`, spec §5.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitReason {
    /// Un glf-update tient son verrou avant l'écriture de nos fichiers : le
    /// helper attend sa fin (limite 2 h), rien n'est encore écrit.
    GlfUpdateRunning,
    /// glf-update a répondu `75` après l'écriture de nos fichiers : le helper
    /// les garde, attend la fin de la mise à jour en cours, puis relance.
    GlfUpdateRetry,
}

/// Issue finale d'une exécution du helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultStatus {
    /// Tout a été appliqué (des avertissements ciblés ont pu être émis pour
    /// des actions après reconstruction, §5.8).
    Success,
    /// Échec après le début des écritures : fichiers restaurés
    /// (glf-update restaure les siens, le helper les siens, §5.1).
    Failure,
    /// Plan refusé avant toute écriture (validation, liste blanche, empreinte
    /// périmée, version de protocole, verrou…). Rien n'a changé.
    Refused,
}

/// Événement du helper (spec §5.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    /// Début d'une étape (identifiant stable, libellé lisible en anglais,
    /// traduit par l'interface à partir de `id`).
    Step {
        /// Identifiant stable de l'étape (voir `docs/protocol/events.md`).
        id: String,
        /// Libellé en anglais.
        label: String,
    },
    /// Ligne de journal (sortie brute de glf-update/nixos-rebuild relayée ;
    /// les séquences ANSI sont retirées côté interface).
    Log {
        /// Flux d'origine.
        stream: LogStream,
        /// Ligne, sans fin de ligne.
        line: String,
    },
    /// Le helper attend (glf-update en cours, §5.9).
    Waiting {
        /// Raison de l'attente.
        reason: WaitReason,
        /// Début de la mise à jour attendue (secondes depuis l'époque Unix), si connu.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
        /// Dernière ligne de progression connue, si disponible.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// Avertissement non bloquant (ex. action après reconstruction en échec, §5.8).
    Warning {
        /// Code stable (voir `docs/protocol/events.md`).
        code: String,
        /// Message en anglais, sans secret.
        message: String,
        /// Panneau concerné, s'il y en a un.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panel: Option<String>,
    },
    /// Résultat final : toujours le **dernier** événement d'une exécution.
    Result {
        /// Issue.
        status: ResultStatus,
        /// Vrai si un redémarrage est nécessaire (mode `boot`, §5.4).
        reboot_required: bool,
        /// Code stable de la raison (voir `docs/protocol/events.md`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// Message en anglais, sans secret.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
}

impl Event {
    /// Sérialise l'événement sur une ligne (sans le `\n` final).
    pub fn to_json_line(&self) -> String {
        // Invariant : ces types ne contiennent que des chaînes, booléens et
        // entiers ; leur sérialisation JSON ne peut pas échouer.
        serde_json::to_string(self).unwrap_or_else(|_| {
            String::from(r#"{"type":"log","stream":"helper","line":"event serialization error"}"#)
        })
    }

    /// Relit une ligne JSON.
    pub fn from_json_line(line: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(line)
    }
}

/// Destination des événements : sortie standard du helper (JSON Lines) et
/// journald, ou collecteur de test. Passée aux actions root
/// ([`PrivilegedAction::run`](crate::PrivilegedAction::run)).
pub trait EventSink {
    /// Émet un événement.
    fn emit(&mut self, event: Event);

    /// Raccourci : début d'étape.
    fn step(&mut self, id: &str, label: &str) {
        self.emit(Event::Step {
            id: id.to_owned(),
            label: label.to_owned(),
        });
    }

    /// Raccourci : ligne de journal du helper.
    fn log(&mut self, line: &str) {
        self.emit(Event::Log {
            stream: LogStream::Helper,
            line: line.to_owned(),
        });
    }

    /// Raccourci : avertissement.
    fn warning(&mut self, code: &str, message: &str, panel: Option<&str>) {
        self.emit(Event::Warning {
            code: code.to_owned(),
            message: message.to_owned(),
            panel: panel.map(str::to_owned),
        });
    }
}

/// Collecteur d'événements en mémoire (tests, mode `--dry-run`).
#[derive(Debug, Default, Clone)]
pub struct VecEventSink {
    /// Événements reçus, dans l'ordre.
    pub events: Vec<Event>,
}

impl EventSink for VecEventSink {
    fn emit(&mut self, event: Event) {
        self.events.push(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_shapes_match_spec() {
        let step = Event::Step {
            id: "stage".into(),
            label: "Preparing files".into(),
        };
        assert_eq!(
            step.to_json_line(),
            r#"{"type":"step","id":"stage","label":"Preparing files"}"#
        );
        let result = Event::Result {
            status: ResultStatus::Success,
            reboot_required: true,
            reason: Some("boot_mode".into()),
            message: None,
        };
        assert_eq!(
            result.to_json_line(),
            r#"{"type":"result","status":"success","reboot_required":true,"reason":"boot_mode"}"#
        );
        let waiting = Event::Waiting {
            reason: WaitReason::GlfUpdateRunning,
            since: Some(1_700_000_000),
            detail: None,
        };
        assert_eq!(
            waiting.to_json_line(),
            r#"{"type":"waiting","reason":"glf_update_running","since":1700000000}"#
        );
    }

    #[test]
    fn round_trip_and_rejections() {
        let line = r#"{"type":"log","stream":"stdout","line":"building..."}"#;
        let event = Event::from_json_line(line).unwrap();
        assert_eq!(event.to_json_line(), line);
        assert!(Event::from_json_line(r#"{"type":"explode"}"#).is_err());
        assert!(Event::from_json_line(r#"{"type":"log","stream":"stdout"}"#).is_err());
        assert!(
            Event::from_json_line(r#"{"type":"log","stream":"stdout","line":"x","extra":1}"#)
                .is_err()
        );
    }

    #[test]
    fn sink_helpers() {
        let mut sink = VecEventSink::default();
        sink.step("stage", "Preparing files");
        sink.log("hello");
        sink.warning("action_failed", "oops", Some("demo"));
        assert_eq!(sink.events.len(), 3);
    }
}
