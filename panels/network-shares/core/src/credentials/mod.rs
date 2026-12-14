//! Fonctionnalité `credentials` du panneau `network-shares` (§4.8) :
//! création d'un fichier d'identifiants cifs, sous `/etc/samba/credentials/`
//! en `0600`. Réglage **immédiat** (hors modifications en attente, §5.6).

pub mod domain;
pub mod infrastructure;

/// État de la fonctionnalité : fichiers existants (lus au chargement).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Credentials {
    files: Vec<String>,
}

impl Credentials {
    /// Remplace la liste des fichiers connus.
    pub fn set_files(&mut self, files: Vec<String>) {
        self.files = files;
    }

    /// Ajoute un fichier qui vient d'être créé.
    pub fn add_file(&mut self, name: &str) {
        if !self.files.iter().any(|f| f == name) {
            self.files.push(name.to_owned());
            self.files.sort();
        }
    }

    /// Fichiers d'identifiants existants.
    pub fn files(&self) -> &[String] {
        &self.files
    }
}
