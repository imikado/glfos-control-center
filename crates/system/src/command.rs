//! Exécution de programmes externes (spec §5.8, §8.1).
//!
//! - **Chemin absolu obligatoire** : jamais de recherche dans `PATH`. Les
//!   chemins des outils sont fixés à la compilation ([`Tools`]).
//! - **Pas de shell** : les arguments passent en `argv`, aucun `sh -c`.
//! - **Délai maximal** : au-delà, tout le groupe de processus est tué
//!   (`SIGKILL`) et l'appel renvoie [`PortError::Timeout`]. Seule la
//!   reconstruction n'a pas de délai (`timeout = None`).
//! - **Entrée standard** facultative, dans un tampon effacé à la libération
//!   (secrets, §8.1).
//! - **Sortie capturée** dans une limite de taille, ou relayée ligne à ligne
//!   ([`run_streaming`]).
//!
//! **Bloquant** : à appeler hors du thread GTK (§7).

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use glfos_core::contract::PortError;
use zeroize::Zeroizing;

/// Taille maximale capturée par défaut pour chaque flux (au-delà, la sortie
/// est lue et jetée, pour ne pas bloquer le programme).
pub const DEFAULT_MAX_OUTPUT: usize = 8 * 1024 * 1024;

/// Nombre maximal d'octets de stderr repris dans un message d'erreur.
const STDERR_TAIL: usize = 4096;

/// Dossier des programmes du système courant, utilisé quand aucun chemin n'est
/// fixé à la compilation (développement). Il appartient à root : un
/// utilisateur ne peut rien y substituer, contrairement à `PATH`.
pub const CURRENT_SYSTEM_BIN: &str = "/run/current-system/sw/bin";

/// Chemins absolus des outils externes partagés, **fixés à la compilation**
/// (spec §8.1, §9) par les variables d'environnement de build :
///
/// | Variable de build | Outil | Repli (développement) |
/// |---|---|---|
/// | `GLFOS_CC_NIX` | `nix` | `/run/current-system/sw/bin/nix` |
/// | `GLFOS_CC_NIX_INSTANTIATE` | `nix-instantiate` | `/run/current-system/sw/bin/nix-instantiate` |
/// | `GLFOS_CC_NIXFMT` | `nixfmt` (facultatif) | `/run/current-system/sw/bin/nixfmt` |
///
/// `package.nix` les fixe aux chemins du store (IMPL-05). Elles ne sont
/// **jamais** lues à l'exécution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools {
    /// `nix` (`nix eval`).
    pub nix: PathBuf,
    /// `nix-instantiate` (`--parse`).
    pub nix_instantiate: PathBuf,
    /// `nixfmt`, facultatif (§8.7).
    pub nixfmt: PathBuf,
}

impl Tools {
    /// Chemins fixés à la compilation (ou replis de développement).
    pub fn from_build() -> Self {
        let pick = |fixed: Option<&str>, name: &str| match fixed {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            _ => Path::new(CURRENT_SYSTEM_BIN).join(name),
        };
        Tools {
            nix: pick(option_env!("GLFOS_CC_NIX"), "nix"),
            nix_instantiate: pick(option_env!("GLFOS_CC_NIX_INSTANTIATE"), "nix-instantiate"),
            nixfmt: pick(option_env!("GLFOS_CC_NIXFMT"), "nixfmt"),
        }
    }
}

impl Default for Tools {
    fn default() -> Self {
        Tools::from_build()
    }
}

/// Vrai si `path` est un fichier exécutable (suit les liens : les programmes
/// du store sont souvent des liens dans `/run/current-system/sw/bin`).
pub fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Programme à lancer.
pub struct CommandSpec {
    program: PathBuf,
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
    clear_env: bool,
    current_dir: Option<PathBuf>,
    stdin: Option<Zeroizing<Vec<u8>>>,
    timeout: Option<Duration>,
    max_output: usize,
}

impl std::fmt::Debug for CommandSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // L'entrée standard peut porter un secret : jamais affichée.
        f.debug_struct("CommandSpec")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("clear_env", &self.clear_env)
            .field("current_dir", &self.current_dir)
            .field("stdin_len", &self.stdin.as_ref().map(|s| s.len()))
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl CommandSpec {
    /// Programme désigné par son **chemin absolu**, délai par défaut de 60 s.
    pub fn new(program: impl Into<PathBuf>) -> Self {
        CommandSpec {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            clear_env: false,
            current_dir: None,
            stdin: None,
            timeout: Some(Duration::from_secs(60)),
            max_output: DEFAULT_MAX_OUTPUT,
        }
    }

    /// Ajoute un argument.
    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.args.push(arg.as_ref().to_owned());
        self
    }

    /// Ajoute des arguments.
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args
            .extend(args.into_iter().map(|a| a.as_ref().to_owned()));
        self
    }

    /// Définit une variable d'environnement.
    pub fn env(mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.env
            .push((key.as_ref().to_owned(), value.as_ref().to_owned()));
        self
    }

    /// Part d'un environnement vide (seules les variables de [`env`](Self::env)).
    pub fn env_clear(mut self) -> Self {
        self.clear_env = true;
        self
    }

    /// Dossier courant du programme.
    pub fn current_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.current_dir = Some(dir.into());
        self
    }

    /// Entrée standard (effacée de la mémoire à la libération).
    pub fn stdin(mut self, input: Zeroizing<Vec<u8>>) -> Self {
        self.stdin = Some(input);
        self
    }

    /// Entrée standard non secrète.
    pub fn stdin_bytes(self, input: &[u8]) -> Self {
        self.stdin(Zeroizing::new(input.to_vec()))
    }

    /// Délai maximal ; `None` : aucun (reconstruction seulement, §5.8).
    pub fn timeout(mut self, timeout: Option<Duration>) -> Self {
        self.timeout = timeout;
        self
    }

    /// Taille maximale capturée par flux.
    pub fn max_output(mut self, bytes: usize) -> Self {
        self.max_output = bytes;
        self
    }

    /// Programme.
    pub fn program(&self) -> &Path {
        &self.program
    }

    fn display_name(&self) -> String {
        self.program.display().to_string()
    }

    fn spawn(&mut self) -> Result<(Child, Option<thread::JoinHandle<()>>), PortError> {
        if !self.program.is_absolute() {
            return Err(PortError::Other(format!(
                "{}: program path must be absolute (no PATH lookup)",
                self.display_name()
            )));
        }
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .stdin(if self.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Groupe de processus propre : un délai dépassé tue aussi les
            // descendants, qui garderaient sinon les tubes ouverts.
            .process_group(0);
        if self.clear_env {
            command.env_clear();
        }
        command.envs(self.env.iter().map(|(k, v)| (k, v)));
        if let Some(dir) = &self.current_dir {
            command.current_dir(dir);
        }
        let mut child = command.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => PortError::Unavailable(self.display_name()),
            _ => PortError::Io {
                path: self.program.clone(),
                message: e.to_string(),
            },
        })?;
        let writer = match (self.stdin.take(), child.stdin.take()) {
            (Some(input), Some(pipe)) => Some(thread::spawn(move || write_stdin(pipe, input))),
            _ => None,
        };
        Ok((child, writer))
    }
}

fn write_stdin(mut pipe: ChildStdin, input: Zeroizing<Vec<u8>>) {
    // Un programme qui ferme son entrée avant la fin (EPIPE) n'est pas une
    // erreur ici : son code de sortie le dira.
    let _ = pipe.write_all(&input);
    drop(pipe);
    drop(input);
}

/// Sortie d'un programme terminé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Statut de fin.
    pub status: ExitStatus,
    /// Sortie standard (tronquée à la limite).
    pub stdout: Vec<u8>,
    /// Sortie d'erreur (tronquée à la limite).
    pub stderr: Vec<u8>,
}

impl CommandOutput {
    /// Vrai si le code de sortie vaut 0.
    pub fn success(&self) -> bool {
        self.status.success()
    }

    /// Sortie standard en texte (UTF-8 avec remplacement).
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// Fin de la sortie d'erreur, pour un message.
    pub fn stderr_tail(&self) -> String {
        let start = self.stderr.len().saturating_sub(STDERR_TAIL);
        String::from_utf8_lossy(&self.stderr[start..])
            .trim()
            .to_owned()
    }
}

/// Code de sortie ou signal, en texte.
pub fn describe_status(status: &ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exit code {code}"),
        (None, Some(signal)) => format!("signal {signal}"),
        (None, None) => "unknown status".to_owned(),
    }
}

/// Erreur [`PortError::Command`] pour une sortie en échec.
pub fn command_error(program: &Path, output: &CommandOutput) -> PortError {
    PortError::Command {
        program: program.to_path_buf(),
        status: describe_status(&output.status),
        stderr: output.stderr_tail(),
    }
}

fn read_capped(mut source: impl Read, max: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match source.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let room = max.saturating_sub(kept.len());
                kept.extend_from_slice(&buf[..n.min(room)]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    kept
}

fn kill_group(child: &mut Child) {
    let pid = rustix::process::Pid::from_child(child);
    if rustix::process::kill_process_group(pid, rustix::process::Signal::KILL).is_err() {
        let _ = child.kill();
    }
}

/// Attend que `child` se termine, au plus jusqu'à `deadline`, **sans le
/// récolter** (`waitid(WNOWAIT)`) : son PID, donc l'identifiant de son groupe,
/// reste réservé, et [`kill_group`] ne peut pas viser un autre processus.
/// Renvoie `false` si le délai est dépassé.
fn wait_exited(child: &Child, deadline: Option<Instant>) -> std::io::Result<bool> {
    use rustix::process::{waitid, Pid, WaitId, WaitIdOptions};
    let pid = Pid::from_child(child);
    let exited = |extra: WaitIdOptions| loop {
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | extra;
        match waitid(WaitId::Pid(pid), options) {
            Ok(status) => return Ok(status.is_some()),
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(std::io::Error::from(e)),
        }
    };
    let Some(deadline) = deadline else {
        return exited(WaitIdOptions::empty());
    };
    let mut pause = Duration::from_millis(1);
    loop {
        if exited(WaitIdOptions::NOHANG)? {
            return Ok(true);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(false);
        }
        thread::sleep(pause.min(deadline - now));
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

/// Tue le groupe de `child` (descendants compris, qui garderaient sinon les
/// tubes ouverts), puis le récolte.
fn finish(child: &mut Child, program: &Path) -> Result<ExitStatus, PortError> {
    kill_group(child);
    child.wait().map_err(|e| PortError::Io {
        path: program.to_path_buf(),
        message: e.to_string(),
    })
}

/// Attend la fin dans le délai, puis récolte ; [`PortError::Timeout`] sinon.
fn wait_and_finish(
    child: &mut Child,
    deadline: Option<Instant>,
    spec: &CommandSpec,
) -> Result<ExitStatus, PortError> {
    let exited = wait_exited(child, deadline).map_err(|e| PortError::Io {
        path: spec.program.clone(),
        message: e.to_string(),
    })?;
    let status = finish(child, &spec.program)?;
    if exited {
        Ok(status)
    } else {
        Err(PortError::Timeout(spec.display_name()))
    }
}

/// Lance le programme et capture ses sorties.
///
/// Erreurs : [`PortError::Unavailable`] si le programme n'existe pas,
/// [`PortError::Timeout`] si le délai est dépassé. Un code de sortie non nul
/// **n'est pas** une erreur ici : voir [`CommandOutput::success`] et
/// [`command_error`].
pub fn run(mut spec: CommandSpec) -> Result<CommandOutput, PortError> {
    let deadline = spec.timeout.map(|t| Instant::now() + t);
    let (mut child, writer) = spec.spawn()?;
    let max = spec.max_output;
    let stdout = child
        .stdout
        .take()
        .map(|s| thread::spawn(move || read_capped(s, max)));
    let stderr = child
        .stderr
        .take()
        .map(|s| thread::spawn(move || read_capped(s, max)));
    let status = wait_and_finish(&mut child, deadline, &spec)?;
    let join =
        |h: Option<thread::JoinHandle<Vec<u8>>>| h.and_then(|h| h.join().ok()).unwrap_or_default();
    let output = CommandOutput {
        status,
        stdout: join(stdout),
        stderr: join(stderr),
    };
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    Ok(output)
}

/// Lance le programme et vérifie qu'il réussit ; renvoie sa sortie.
pub fn run_checked(spec: CommandSpec) -> Result<CommandOutput, PortError> {
    let program = spec.program.clone();
    let output = run(spec)?;
    if output.success() {
        Ok(output)
    } else {
        Err(command_error(&program, &output))
    }
}

/// Flux d'une ligne relayée par [`run_streaming`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputStream {
    /// Sortie standard.
    Stdout,
    /// Sortie d'erreur.
    Stderr,
}

/// Longueur maximale d'une ligne relayée (au-delà, elle est coupée en morceaux).
const MAX_LINE: usize = 64 * 1024;

fn forward_lines(
    source: impl Read,
    stream: OutputStream,
    tx: mpsc::Sender<(OutputStream, String)>,
) {
    let mut reader = BufReader::new(source);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader
            .by_ref()
            .take(MAX_LINE as u64)
            .read_until(b'\n', &mut line)
        {
            Ok(0) => break,
            Ok(_) => {
                while matches!(line.last(), Some(b'\n' | b'\r')) {
                    line.pop();
                }
                let text = String::from_utf8_lossy(&line).into_owned();
                if tx.send((stream, text)).is_err() {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

/// Lance le programme et relaie chaque ligne de ses sorties à `on_line`, au
/// fil de l'eau, dans le thread appelant. Renvoie le statut de fin.
///
/// Avec `timeout = None`, attend sans limite (reconstruction, §5.8).
pub fn run_streaming(
    mut spec: CommandSpec,
    on_line: &mut dyn FnMut(OutputStream, &str),
) -> Result<ExitStatus, PortError> {
    let deadline = spec.timeout.map(|t| Instant::now() + t);
    let (mut child, writer) = spec.spawn()?;
    let (tx, rx) = mpsc::channel();
    let mut readers = Vec::new();
    for (pipe, stream) in [
        (
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
            OutputStream::Stdout,
        ),
        (
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
            OutputStream::Stderr,
        ),
    ] {
        if let Some(pipe) = pipe {
            let tx = tx.clone();
            readers.push(thread::spawn(move || forward_lines(pipe, stream, tx)));
        }
    }
    drop(tx);
    let mut timed_out = false;
    loop {
        let received = match deadline {
            None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            Some(deadline) => rx.recv_timeout(deadline.saturating_duration_since(Instant::now())),
        };
        match received {
            Ok((stream, line)) => on_line(stream, &line),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                timed_out = true;
                break;
            }
        }
    }
    let status = if timed_out {
        finish(&mut child, &spec.program)?;
        Err(PortError::Timeout(spec.display_name()))
    } else {
        wait_and_finish(&mut child, deadline, &spec)
    };
    for reader in readers {
        let _ = reader.join();
    }
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Programmes de base : chemins absolus pris dans l'environnement de test
    /// (`nix develop`), jamais via `PATH` dans le code testé.
    fn which(name: &str) -> Option<PathBuf> {
        std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|dir| dir.join(name))
                .find(|p| is_executable(p))
        })
    }

    fn sh() -> PathBuf {
        which("sh").expect("sh dans l'environnement de test")
    }

    #[test]
    fn relative_program_is_refused() {
        let err = run(CommandSpec::new("sh")).unwrap_err();
        assert!(err.to_string().contains("absolute"), "{err}");
    }

    #[test]
    fn missing_program_is_unavailable() {
        let err = run(CommandSpec::new("/nonexistent/glfos-cc-test")).unwrap_err();
        assert!(matches!(err, PortError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn captures_output_status_and_stdin() {
        let out = run(CommandSpec::new(sh())
            .args(["-c", "cat; echo err >&2; exit 3"])
            .stdin_bytes(b"hello"))
        .unwrap();
        assert_eq!(out.stdout, b"hello");
        assert_eq!(out.stderr_tail(), "err");
        assert_eq!(out.status.code(), Some(3));
        let err = command_error(Path::new("/bin/x"), &out);
        assert!(err.to_string().contains("exit code 3"), "{err}");
        assert!(run_checked(CommandSpec::new(sh()).args(["-c", "exit 1"])).is_err());
    }

    #[test]
    fn arguments_are_not_interpreted_by_a_shell() {
        let echo = which("echo").unwrap();
        let out = run_checked(CommandSpec::new(echo).arg("$(id); `id` ; | > x")).unwrap();
        assert_eq!(out.stdout_text(), "$(id); `id` ; | > x\n");
    }

    #[test]
    fn env_can_be_cleared() {
        let out = run_checked(
            CommandSpec::new(sh())
                .args(["-c", "echo \"${HOME:-none}:$FOO\""])
                .env_clear()
                .env("FOO", "bar"),
        )
        .unwrap();
        assert_eq!(out.stdout_text(), "none:bar\n");
    }

    #[test]
    fn timeout_kills_the_process_group() {
        let start = Instant::now();
        // Le petit-fils `sleep` garde stdout ouvert : il doit être tué aussi.
        let err = run(CommandSpec::new(sh())
            .args(["-c", "sleep 30 & sleep 30"])
            .timeout(Some(Duration::from_millis(200))))
        .unwrap_err();
        assert!(matches!(err, PortError::Timeout(_)), "{err:?}");
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn output_is_capped() {
        let out = run(CommandSpec::new(sh())
            .args([
                "-c",
                "i=0; while [ $i -lt 1000 ]; do echo 0123456789; i=$((i+1)); done",
            ])
            .max_output(100))
        .unwrap();
        assert_eq!(out.stdout.len(), 100);
        assert!(out.success());
    }

    #[test]
    fn streaming_relays_lines_in_order_per_stream() {
        let mut lines = Vec::new();
        let status = run_streaming(
            CommandSpec::new(sh()).args(["-c", "echo a; echo b >&2; printf 'c\\r\\n'; echo d"]),
            &mut |stream, line| lines.push((stream, line.to_owned())),
        )
        .unwrap();
        assert!(status.success());
        let stdout: Vec<_> = lines
            .iter()
            .filter(|(s, _)| *s == OutputStream::Stdout)
            .map(|(_, l)| l.as_str())
            .collect();
        assert_eq!(stdout, ["a", "c", "d"]);
        assert!(lines.contains(&(OutputStream::Stderr, "b".to_owned())));
    }

    #[test]
    fn streaming_times_out() {
        let err = run_streaming(
            CommandSpec::new(sh())
                .args(["-c", "echo start; sleep 30"])
                .timeout(Some(Duration::from_millis(200))),
            &mut |_, _| {},
        )
        .unwrap_err();
        assert!(matches!(err, PortError::Timeout(_)), "{err:?}");
    }

    #[test]
    fn tools_have_absolute_paths() {
        let tools = Tools::from_build();
        assert!(tools.nix.is_absolute());
        assert!(tools.nix_instantiate.is_absolute());
        assert!(tools.nixfmt.is_absolute());
    }

    #[test]
    fn debug_never_shows_stdin() {
        let spec = CommandSpec::new("/bin/true").stdin_bytes(b"hunter2");
        let shown = format!("{spec:?}");
        assert!(!shown.contains("hunter2"));
        assert!(shown.contains("stdin_len"));
    }
}
