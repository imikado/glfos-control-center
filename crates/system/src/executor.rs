//! Lancement du helper privilégié par `pkexec` (port [`PrivilegedExecutor`],
//! spec §5.1 étape 5, §5.2, §5.3, §5.5).
//!
//! ```text
//! pkexec <helper absolu> <apply|immediate> [--dry-run]
//! stdin  : ApplyRequest (1 ligne) + un secret par ligne, puis EOF
//! stdout : événements JSON Lines → `events`
//! stderr : relayé en événements `log` (flux `stderr`)
//! ```
//!
//! - Chemins absolus de `pkexec` et du helper ([`SystemPaths`] : fixés au
//!   paquet, surchargeables par `GLFOS_CC_PKEXEC` / `GLFOS_CC_HELPER` pour
//!   les tests avec un faux `pkexec`).
//! - Les secrets ne passent que par l'entrée standard, dans un tampon effacé
//!   à la libération ; jamais en argument ni dans un fichier (§8.1).
//! - Aucun délai : une reconstruction n'est jamais interrompue (§5.8).
//! - Codes `126`/`127` de `pkexec` : [`ExecutionOutcome::AuthenticationCancelled`].
//!
//! **Bloquant pendant toute l'application** : à appeler hors du thread GTK (§7).

use std::path::PathBuf;

use glfos_core::contract::{ExecutionOptions, ExecutionOutcome, PortError, PrivilegedExecutor};
use glfos_core::entity::{encode_helper_input, ApplyRequest, HelperExit};
use glfos_core::SystemPaths;
use glfos_panel_api::{Event, EventSink, LogStream, Secret};

use crate::command::{describe_status, run_streaming, CommandSpec, OutputStream};

/// Implémentation de [`PrivilegedExecutor`] par `pkexec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkexecExecutor {
    pkexec: PathBuf,
    helper: PathBuf,
}

impl PkexecExecutor {
    /// `pkexec` et helper de `paths`.
    pub fn new(paths: &SystemPaths) -> Self {
        PkexecExecutor {
            pkexec: paths.pkexec.clone(),
            helper: paths.helper.clone(),
        }
    }

    /// Arguments passés à `pkexec` (sans secret ni valeur saisie).
    pub fn arguments(&self, request: &ApplyRequest, options: ExecutionOptions) -> Vec<String> {
        let mut args = vec![
            self.helper.display().to_string(),
            request.command.as_str().to_owned(),
        ];
        if options.dry_run {
            args.push("--dry-run".to_owned());
        }
        args
    }
}

/// Une ligne de stdout du helper → événement. Une ligne qui n'est pas un
/// événement valide (sortie inattendue) est relayée comme journal, pour ne
/// rien perdre au diagnostic.
pub fn event_from_stdout(line: &str) -> Event {
    Event::from_json_line(line).unwrap_or_else(|_| Event::Log {
        stream: LogStream::Stdout,
        line: line.to_owned(),
    })
}

/// Code de sortie de `pkexec` → issue.
pub fn outcome_of(code: Option<i32>, description: String) -> ExecutionOutcome {
    match code {
        Some(126 | 127) => ExecutionOutcome::AuthenticationCancelled,
        Some(code) => match HelperExit::from_code(code) {
            Some(exit) => ExecutionOutcome::Exited(exit),
            None => ExecutionOutcome::Abnormal(description),
        },
        None => ExecutionOutcome::Abnormal(description),
    }
}

impl PrivilegedExecutor for PkexecExecutor {
    fn execute(
        &self,
        request: &ApplyRequest,
        secrets: &[Secret],
        options: ExecutionOptions,
        events: &mut dyn EventSink,
    ) -> Result<ExecutionOutcome, PortError> {
        if !self.helper.is_absolute() {
            return Err(PortError::Other(format!(
                "helper path must be absolute: {}",
                self.helper.display()
            )));
        }
        let input = encode_helper_input(request, secrets)
            .map_err(|e| PortError::Other(format!("cannot encode helper input: {e}")))?;
        let spec = CommandSpec::new(&self.pkexec)
            .args(self.arguments(request, options))
            .stdin(input)
            .timeout(None);
        let status = run_streaming(spec, &mut |stream, line| match stream {
            OutputStream::Stdout => events.emit(event_from_stdout(line)),
            OutputStream::Stderr => events.emit(Event::Log {
                stream: LogStream::Stderr,
                line: line.to_owned(),
            }),
        })?;
        Ok(outcome_of(status.code(), describe_status(&status)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_core::entity::{ApplyPlan, HelperCommand, SecretId};
    use glfos_panel_api::{RebuildMode, ResultStatus, VecEventSink};
    use secrecy::SecretString;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    fn sh() -> PathBuf {
        std::env::var_os("PATH")
            .and_then(|p| {
                std::env::split_paths(&p)
                    .map(|d| d.join("sh"))
                    .find(|p| crate::command::is_executable(p))
            })
            .unwrap()
    }

    /// Faux `pkexec` : exécute le « helper » donné avec ses arguments.
    /// Faux helper : recopie son entrée dans `stdin.txt`, ses arguments dans
    /// `args.txt`, émet des événements et sort avec `$CODE`.
    fn fakes(dir: &Path, code: i32) -> SystemPaths {
        let sh = sh();
        let pkexec = dir.join("pkexec");
        std::fs::write(&pkexec, format!("#!{}\nexec \"$@\"\n", sh.display())).unwrap();
        let helper = dir.join("helper");
        std::fs::write(
            &helper,
            format!(
                "#!{sh}\ncat > {d}/stdin.txt\necho \"$@\" > {d}/args.txt\n\
                 echo '{{\"type\":\"step\",\"id\":\"stage\",\"label\":\"Preparing files\"}}'\n\
                 echo 'not json'\n\
                 echo 'oops' >&2\n\
                 echo '{{\"type\":\"result\",\"status\":\"success\",\"reboot_required\":false}}'\n\
                 exit {code}\n",
                sh = sh.display(),
                d = dir.display()
            ),
        )
        .unwrap();
        for p in [&pkexec, &helper] {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut paths = SystemPaths::under_root(dir);
        paths.pkexec = pkexec;
        paths.helper = helper;
        paths
    }

    fn request(secret: bool) -> ApplyRequest {
        ApplyRequest::new(
            HelperCommand::Apply,
            ApplyPlan {
                rebuild: RebuildMode::Switch,
                wiring: vec![],
                panels: vec![],
                secrets: if secret {
                    vec![SecretId::new("demo:pin").unwrap()]
                } else {
                    vec![]
                },
            },
        )
    }

    #[test]
    fn helper_receives_plan_and_secrets_on_stdin_and_events_are_relayed() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = fakes(tmp.path(), 0);
        let executor = PkexecExecutor::new(&paths);
        let secret = Secret::new(
            SecretId::new("demo:pin").unwrap(),
            SecretString::from("hunter2".to_owned()),
        );
        let mut sink = VecEventSink::default();
        let outcome = executor
            .execute(
                &request(true),
                &[secret],
                ExecutionOptions { dry_run: true },
                &mut sink,
            )
            .unwrap();
        assert_eq!(outcome, ExecutionOutcome::Exited(HelperExit::Success));

        let args = std::fs::read_to_string(tmp.path().join("args.txt")).unwrap();
        assert_eq!(args.trim(), "apply --dry-run");
        assert!(!args.contains("hunter2"));
        let stdin = std::fs::read_to_string(tmp.path().join("stdin.txt")).unwrap();
        let mut lines = stdin.lines();
        assert!(lines.next().unwrap().starts_with("{\"protocol\":1"));
        assert_eq!(
            lines.next().unwrap(),
            r#"{"id":"demo:pin","value":"hunter2"}"#
        );

        assert!(sink
            .events
            .iter()
            .any(|e| matches!(e, Event::Step { id, .. } if id == "stage")));
        assert!(sink.events.contains(&Event::Log {
            stream: LogStream::Stdout,
            line: "not json".into()
        }));
        assert!(sink.events.contains(&Event::Log {
            stream: LogStream::Stderr,
            line: "oops".into()
        }));
        assert!(sink.events.iter().any(|e| matches!(
            e,
            Event::Result {
                status: ResultStatus::Success,
                ..
            }
        )));
    }

    #[test]
    fn exit_codes_are_translated() {
        for (code, expected) in [
            (2, ExecutionOutcome::Exited(HelperExit::Refused)),
            (126, ExecutionOutcome::AuthenticationCancelled),
            (127, ExecutionOutcome::AuthenticationCancelled),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let executor = PkexecExecutor::new(&fakes(tmp.path(), code));
            let outcome = executor
                .execute(
                    &request(false),
                    &[],
                    ExecutionOptions::default(),
                    &mut VecEventSink::default(),
                )
                .unwrap();
            assert_eq!(outcome, expected, "code {code}");
        }
        assert!(matches!(
            outcome_of(Some(99), "exit code 99".into()),
            ExecutionOutcome::Abnormal(_)
        ));
        assert!(matches!(
            outcome_of(None, "signal 9".into()),
            ExecutionOutcome::Abnormal(_)
        ));
    }

    #[test]
    fn missing_pkexec_is_unavailable() {
        let tmp = tempfile::tempdir().unwrap();
        let executor = PkexecExecutor::new(&SystemPaths::under_root(tmp.path()));
        let err = executor
            .execute(
                &request(false),
                &[],
                ExecutionOptions::default(),
                &mut VecEventSink::default(),
            )
            .unwrap_err();
        assert!(matches!(err, PortError::Unavailable(_)), "{err:?}");
    }
}
