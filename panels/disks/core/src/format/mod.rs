//! Fonctionnalité `format` du panneau `disks` (§4.8, §5.6) : formatage GPT +
//! ext4 d'un disque entier, avec étiquette et propriétaire. **Action
//! immédiate** du helper : jamais en attente, jamais dans une reconstruction.
//!
//! Garde-fous, dans cet ordre :
//! 1. la page grise le bouton d'un disque monté ou système
//!    ([`domain::check_disk`]) et demande une confirmation qui affiche le
//!    modèle et la taille ;
//! 2. le handler root ([`crate::privileged`]) **revérifie tout** sur une
//!    lecture neuve de `lsblk` : nom de périphérique de la liste fermée, disque
//!    toujours identique (taille, modèle, série), ni monté, ni système ;
//! 3. en développement, jamais de vrai formatage : faux `sgdisk` et
//!    `mkfs.ext4` de `tests/fixtures/bin/`, ou le mode `--demo`.
//!
//! - `domain/` : contrôles, étiquette, port `DiskFormatter` ;
//! - `infrastructure/` : adaptateur helper, adaptateur de démonstration.

pub mod domain;
pub mod infrastructure;

use std::sync::Arc;

use domain::{DiskFormatter, FormatError, FormatRequest};

/// La fonctionnalité : le port du formatage.
#[derive(Clone)]
pub struct Format {
    formatter: Arc<dyn DiskFormatter>,
    owners: Vec<domain::Owner>,
}

impl std::fmt::Debug for Format {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Format").finish_non_exhaustive()
    }
}

impl Format {
    /// Fonctionnalité utilisant ce formateur.
    pub fn new(formatter: Arc<dyn DiskFormatter>) -> Self {
        Format {
            formatter,
            owners: Vec::new(),
        }
    }

    /// Intègre les propriétaires possibles lus au chargement.
    pub fn set_owners(&mut self, owners: Vec<domain::Owner>) {
        self.owners = owners;
    }

    /// Comptes pouvant posséder le disque formaté.
    pub fn owners(&self) -> &[domain::Owner] {
        &self.owners
    }

    /// Le formateur, à emporter sur un thread de travail (le formatage ne
    /// bloque jamais le thread GTK).
    pub fn formatter(&self) -> Arc<dyn DiskFormatter> {
        Arc::clone(&self.formatter)
    }

    /// Cas d'usage : formate. Bloquant.
    pub fn run(&self, request: &FormatRequest) -> Result<(), FormatError> {
        domain::validate_request(request).map_err(|e| FormatError::Failed(e.message))?;
        self.formatter.format(request)
    }
}
