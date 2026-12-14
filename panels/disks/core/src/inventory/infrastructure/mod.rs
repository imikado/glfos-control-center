//! Adaptateurs du port `BlockSource` : `lsblk --json` sur le système, texte
//! fixé pour la démonstration et les tests.

use std::path::PathBuf;
use std::time::Duration;

use glfos_system::command::{self, CommandSpec};

use super::domain::BlockSource;
use crate::shared::{lsblk_args, parse_lsblk, Disk, Programs};

/// Lecture par `lsblk`.
#[derive(Debug, Clone)]
pub struct LsblkSource {
    program: PathBuf,
    /// Bac à sable : un `lsblk` absent donne un inventaire vide au lieu d une
    /// erreur (aucun faux `lsblk` posé dans la racine simulée). Jamais sur le
    /// vrai système.
    optional: bool,
}

impl LsblkSource {
    /// `lsblk` du système (chemin fixé à la compilation).
    pub fn system() -> Self {
        LsblkSource {
            program: Programs::from_build().lsblk,
            optional: false,
        }
    }

    /// `lsblk` d une racine simulée, facultatif.
    pub fn sandboxed(program: impl Into<PathBuf>) -> Self {
        LsblkSource {
            program: program.into(),
            optional: true,
        }
    }

    /// Autre exécutable (faux `lsblk` des tests).
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        LsblkSource {
            program: program.into(),
            optional: false,
        }
    }
}

impl BlockSource for LsblkSource {
    fn read(&self) -> Result<Vec<Disk>, String> {
        if self.optional && !self.program.exists() {
            return Ok(Vec::new());
        }
        let spec = CommandSpec::new(&self.program)
            .args(lsblk_args())
            .timeout(Some(Duration::from_secs(20)));
        let output = command::run_checked(spec).map_err(|e| e.to_string())?;
        parse_lsblk(&output.stdout_text())
    }
}

/// Sortie `lsblk` donnée en texte (démonstration, tests).
#[derive(Debug, Clone)]
pub struct StaticSource(pub String);

impl BlockSource for StaticSource {
    fn read(&self) -> Result<Vec<Disk>, String> {
        parse_lsblk(&self.0)
    }
}

/// Source en échec (tests de l'état `Degraded`).
#[derive(Debug, Clone)]
pub struct FailingSource(pub String);

impl BlockSource for FailingSource {
    fn read(&self) -> Result<Vec<Disk>, String> {
        Err(self.0.clone())
    }
}
