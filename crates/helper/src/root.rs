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
