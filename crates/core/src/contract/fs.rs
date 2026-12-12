use std::path::Path;

use glfos_panel_api::ExpectedFile;

use super::PortError;

/// Nature d'une entrée du système de fichiers (sans suivre les liens).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    /// Fichier ordinaire.
    File,
    /// Dossier.
    Dir,
    /// Lien symbolique (jamais suivi lors d'une écriture en root, §8.1).
    Symlink,
    /// Autre (socket, périphérique…).
    Other,
}

/// Métadonnées d'une entrée, lues **sans suivre** un lien symbolique.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    /// Nature.
    pub kind: FileKind,
    /// Droits (`st_mode & 0o7777`).
    pub mode: u32,
    /// Propriétaire.
    pub uid: u32,
    /// Groupe.
    pub gid: u32,
    /// Taille en octets.
    pub len: u64,
}

/// Accès aux fichiers (spec §4.2, §8.1). Les chemins sont des chemins réels,
/// déjà résolus par [`SystemPaths`](crate::SystemPaths).
///
/// Côté interface, seules les lectures servent. Les écritures sont
/// utilisées par le helper, en root : atomiques (fichier temporaire dans le
/// même dossier, `fsync`, `rename`, `fsync` du dossier), sans suivre de lien
/// symbolique (`O_NOFOLLOW`, `openat`), droits explicites.
pub trait FileSystem: Send + Sync {
    /// Lit un fichier entier ; `Ok(None)` s'il n'existe pas. Une autre erreur
    /// (droits, lien, E/S) est une erreur : jamais confondue avec « absent ».
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, PortError>;

    /// Métadonnées sans suivre les liens ; `Ok(None)` si absent.
    fn metadata(&self, path: &Path) -> Result<Option<FileInfo>, PortError>;

    /// Noms des entrées d'un dossier, triés.
    fn list_dir(&self, path: &Path) -> Result<Vec<String>, PortError>;

    /// Écriture atomique avec les droits `mode`.
    fn write_atomic(&self, path: &Path, contents: &[u8], mode: u32) -> Result<(), PortError>;

    /// Suppression d'un fichier ; pas d'erreur s'il est déjà absent.
    fn remove_file(&self, path: &Path) -> Result<(), PortError>;

    /// Création d'un dossier et de ses parents, avec les droits `mode`.
    fn create_dir_all(&self, path: &Path, mode: u32) -> Result<(), PortError>;

    /// Lit un fichier et calcule son état attendu (empreinte SHA-256 ou
    /// `absent`), à reporter dans les [`FileOp`](glfos_panel_api::FileOp) (§5.8).
    fn read_expected(&self, path: &Path) -> Result<(Option<Vec<u8>>, ExpectedFile), PortError> {
        let content = self.read(path)?;
        let expected = ExpectedFile::from_content(content.as_deref());
        Ok((content, expected))
    }
}
