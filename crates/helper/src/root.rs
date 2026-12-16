//! [`RootSystem`] offert aux actions des panneaux (spec §4.3, §5.2, §8.1).
//!
//! - chemins système déplacés sous `GLFOS_CC_ROOT` dans un binaire de test ;
//! - aucun lien suivi, écritures atomiques (port `FileSystem` strict) ;
//! - rien sous `/etc/nixos` : seule la transaction du helper y écrit ;
//! - programmes lancés par chemin absolu, sans shell, avec un délai ;
//! - en `--dry-run`, écritures et commandes décrites sans être faites.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use glfos_panel_api::{ActionError, CommandOutput, EventSink, RootSystem};

use crate::context::Context;

/// Programmes du système courant, sous la racine simulée.
const SANDBOX_BIN: &str = "/run/current-system/sw/bin";

/// Système root des actions.
pub struct ActionRoot<'a> {
    ctx: &'a Context,
    dry_run: bool,
    /// Lignes « dry run » à émettre (le trait ne reçoit pas le journal).
    pub notes: RefCell<Vec<String>>,
}

impl<'a> ActionRoot<'a> {
    /// Nouveau système root.
    pub fn new(ctx: &'a Context, dry_run: bool) -> Self {
        ActionRoot {
            ctx,
            dry_run,
            notes: RefCell::new(Vec::new()),
        }
    }

    /// Émet les notes accumulées.
    pub fn flush(&self, log: &mut dyn EventSink) {
        for note in self.notes.borrow_mut().drain(..) {
            log.log(&note);
        }
    }

    fn note(&self, line: String) {
        self.notes.borrow_mut().push(line);
    }

    /// Vrai sous une racine simulée (`GLFOS_CC_ROOT`).
    fn sandboxed(&self) -> bool {
        self.resolve(Path::new("/")) != Path::new("/")
    }

    /// Sous racine simulée, un programme ne sort jamais du bac à sable : il est
    /// cherché dans `<racine>/run/current-system/sw/bin/<nom>` (où les tests
    /// posent leurs faux programmes), et tout argument qui est un chemin
    /// absolu (ou `--option=/chemin`) passe sous la racine (BUG-QA-03-005).
    /// Hors bac à sable : identité.
    fn sandboxed_command(
        &self,
        program: &Path,
        args: &[OsString],
    ) -> Result<(PathBuf, Vec<OsString>), ActionError> {
        if !self.sandboxed() {
            return Ok((program.to_owned(), args.to_vec()));
        }
        let root = self.resolve(Path::new("/"));
        let program = if program.starts_with(&root) {
            program.to_owned()
        } else {
            let name = program.file_name().ok_or_else(|| {
                ActionError::Refused(format!("{}: program name expected", program.display()))
            })?;
            self.resolve(&Path::new(SANDBOX_BIN).join(name))
        };
        let mut mapped = Vec::with_capacity(args.len());
        for arg in args {
            mapped.push(sandboxed_arg(self, &root, arg)?);
        }
        Ok((program, mapped))
    }

    fn checked(&self, path: &Path) -> Result<PathBuf, ActionError> {
        if !path.is_absolute()
            || path
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return Err(ActionError::Refused(format!(
                "{}: absolute path without '..' expected",
                path.display()
            )));
        }
        let real = self.resolve(path);
        if real.starts_with(&self.ctx.ports.paths.etc_nixos) {
            return Err(ActionError::Refused(format!(
                "{}: actions never write to /etc/nixos",
                path.display()
            )));
        }
        Ok(real)
    }
}

/// Argument de commande sous la racine simulée : un chemin absolu (ou la
/// valeur de `--option=/chemin`) est déplacé sous la racine ; `..` refusé.
fn sandboxed_arg(
    sys: &ActionRoot<'_>,
    root: &Path,
    arg: &OsString,
) -> Result<OsString, ActionError> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let bytes = arg.as_bytes();
    let (prefix, value) = match bytes.iter().position(|b| *b == b'=') {
        Some(i) if bytes.starts_with(b"-") && bytes.get(i + 1) == Some(&b'/') => {
            (&bytes[..=i], &bytes[i + 1..])
        }
        _ => (&bytes[..0], bytes),
    };
    if !value.starts_with(b"/") {
        return Ok(arg.clone());
    }
    let path = Path::new(std::ffi::OsStr::from_bytes(value));
    if path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(ActionError::Refused(format!(
            "{}: path argument without '..' expected",
            path.display()
        )));
    }
    if path.starts_with(root) {
        return Ok(arg.clone());
    }
    let mut out = prefix.to_vec();
    out.extend_from_slice(sys.resolve(path).as_os_str().as_bytes());
    Ok(OsString::from_vec(out))
}

fn io(path: &Path, e: impl std::fmt::Display) -> ActionError {
    ActionError::Io {
        path: path.to_owned(),
        message: e.to_string(),
    }
}

impl RootSystem for ActionRoot<'_> {
    fn dry_run(&self) -> bool {
        self.dry_run
    }

    fn read_file(&self, path: &Path) -> Result<Option<Vec<u8>>, ActionError> {
        let real = self.resolve(path);
        self.ctx.ports.fs.read(&real).map_err(|e| io(path, e))
    }

    fn write_file(
        &self,
        path: &Path,
        contents: &[u8],
        mode: u32,
        owner: Option<(u32, u32)>,
    ) -> Result<(), ActionError> {
        let real = self.checked(path)?;
        if self.dry_run {
            self.note(format!(
                "dry run: would write {} ({} bytes, mode {mode:o})",
                path.display(),
                contents.len()
            ));
            return Ok(());
        }
        self.ctx
            .ports
            .fs
            .write_atomic(&real, contents, mode)
            .map_err(|e| io(path, e))?;
        if let Some((uid, gid)) = owner {
            self.ctx
                .host
                .set_owner(&real, uid, gid)
                .map_err(|e| io(path, e))?;
        }
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> Result<(), ActionError> {
        let real = self.checked(path)?;
        if self.dry_run {
            self.note(format!("dry run: would delete {}", path.display()));
            return Ok(());
        }
        self.ctx
            .ports
            .fs
            .remove_file(&real)
            .map_err(|e| io(path, e))
    }

    fn create_dir_all(&self, path: &Path, mode: u32) -> Result<(), ActionError> {
        let real = self.checked(path)?;
        if self.dry_run {
            self.note(format!(
                "dry run: would create {} (mode {mode:o})",
                path.display()
            ));
            return Ok(());
        }
        self.ctx
            .ports
            .fs
            .create_dir_all(&real, mode)
            .map_err(|e| io(path, e))
    }

    fn run(
        &self,
        program: &Path,
        args: &[OsString],
        stdin: Option<&[u8]>,
    ) -> Result<CommandOutput, ActionError> {
        if !program.is_absolute() {
            return Err(ActionError::Refused(format!(
                "{}: programs are called by absolute path",
                program.display()
            )));
        }
        let (program, args) = self.sandboxed_command(program, args)?;
        let (program, args) = (program.as_path(), args.as_slice());
        if self.dry_run {
            // Les arguments peuvent nommer un utilisateur, jamais un secret
            // (les secrets passent par stdin) : ils sont journalisés.
            self.note(format!(
                "dry run: would run {} {}",
                program.display(),
                args.iter()
                    .map(|a| a.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
            return Ok(CommandOutput {
                status: Some(0),
                ..CommandOutput::default()
            });
        }
        self.ctx
            .host
            .run_capture(program, args, stdin, self.ctx.settings.action_timeout)
            .map_err(|e| ActionError::Command {
                program: program.to_owned(),
                status: "not run".into(),
                stderr: e.to_string(),
            })
    }

    fn resolve(&self, path: &Path) -> PathBuf {
        self.ctx.ports.paths.resolve(path)
    }
}
