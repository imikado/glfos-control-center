//! Chargement d'un panneau sur une arborescence et observation de son état,
//! comme le fait la fenêtre principale (spec §4.3).

use glfos_panel_api::{
    Availability, ChangeDescription, Contribution, FileOp, Issue, MigrationItem, PanelBackend,
    PanelError, Severity, ValidationError,
};

use crate::ports::TestPorts;
use crate::tree::NixosTree;

/// Un panneau chargé et ses doublures.
pub struct Session<B> {
    /// Doublures (dont le [`MemFs`](crate::doubles::MemFs) de l'arborescence).
    pub ports: TestPorts,
    /// Backend chargé.
    pub backend: B,
}

/// Ce qu'une migration expose, pour comparer deux états.
#[derive(Debug, Clone, PartialEq)]
pub struct MigrationView {
    /// Identifiant.
    pub id: &'static str,
    /// Version de départ.
    pub source: u32,
    /// Version d'arrivée.
    pub target: u32,
    /// Éléments.
    pub items: Vec<MigrationItem>,
    /// `operations(&[])`.
    pub operations: Result<Vec<FileOp>, PanelError>,
}

/// Tout ce que la fenêtre peut observer d'un backend, sans E/S.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    /// `availability()`.
    pub availability: Availability,
    /// `health()`.
    pub health: Vec<Issue>,
    /// `has_pending_changes()`.
    pub has_pending: bool,
    /// `pending_summary()`.
    pub summary: Vec<ChangeDescription>,
    /// `validate()`.
    pub validate: Result<(), Vec<ValidationError>>,
    /// `contribution()`.
    pub contribution: Result<Contribution, PanelError>,
    /// `migrations()`.
    pub migrations: Vec<MigrationView>,
}

impl Observation {
    /// Observe un backend.
    pub fn of(backend: &dyn PanelBackend) -> Self {
        Observation {
            availability: backend.availability(),
            health: backend.health(),
            has_pending: backend.has_pending_changes(),
            summary: backend.pending_summary(),
            validate: backend.validate(),
            contribution: backend.contribution(),
            migrations: backend
                .migrations()
                .iter()
                .map(|m| MigrationView {
                    id: m.id(),
                    source: m.source_version(),
                    target: m.target_version(),
                    items: m.items(),
                    operations: m.operations(&[]),
                })
                .collect(),
        }
    }

    /// Vrai si le panneau est en `Degraded`.
    pub fn is_degraded(&self) -> bool {
        matches!(self.availability, Availability::Degraded(_))
    }

    /// Opérations de toutes les migrations (dans l'ordre), ou l'erreur de la
    /// première migration qui échoue.
    pub fn migration_ops(&self) -> Result<Vec<FileOp>, String> {
        let mut out = Vec::new();
        for m in &self.migrations {
            match &m.operations {
                Ok(ops) => out.extend(ops.iter().cloned()),
                Err(e) => return Err(format!("migration {} failed: {e}", m.id)),
            }
        }
        Ok(out)
    }

    /// Invariants de cohérence, vrais dans tout état (spec §4.3) :
    /// - `Degraded` porte au moins un problème et refuse de contribuer ;
    /// - hors `Degraded`, `contribution()` réussit dès que `validate()` réussit ;
    /// - « modifications en attente » ⇔ contribution non vide ⇔ résumé non vide.
    pub fn check_invariants(&self) -> Result<(), String> {
        match &self.availability {
            Availability::Degraded(issues) => {
                if issues.is_empty() {
                    return Err("availability is Degraded without any issue".into());
                }
                if let Ok(c) = &self.contribution {
                    return Err(format!(
                        "panel is Degraded but still produces a contribution ({} file operations)",
                        c.files.len()
                    ));
                }
            }
            Availability::Available | Availability::Hidden(_) => {
                if self.validate.is_ok() {
                    match &self.contribution {
                        Err(PanelError::Degraded(_)) => {
                            return Err(
                                "contribution() says Degraded but availability() does not".into()
                            )
                        }
                        Err(e) => {
                            return Err(format!(
                                "contribution() fails on a valid, available panel: {e}"
                            ))
                        }
                        Ok(c) => {
                            if self.has_pending == c.is_empty() {
                                return Err(format!(
                                    "has_pending_changes() = {} but the contribution is {}",
                                    self.has_pending,
                                    if c.is_empty() { "empty" } else { "not empty" }
                                ));
                            }
                        }
                    }
                }
                if self.has_pending && self.summary.is_empty() {
                    return Err("pending changes without any line in pending_summary()".into());
                }
                if !self.has_pending && !self.summary.is_empty() {
                    return Err(format!(
                        "pending_summary() lists {} change(s) but has_pending_changes() is false",
                        self.summary.len()
                    ));
                }
            }
        }
        Ok(())
    }

    /// Problèmes de gravité `Error`.
    pub fn errors(&self) -> Vec<&Issue> {
        self.health
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .collect()
    }
}

impl<B: PanelBackend> Session<B> {
    /// Observe le backend.
    pub fn observe(&self) -> Observation {
        Observation::of(&self.backend)
    }

    /// Arborescence `/etc/nixos` actuelle.
    pub fn tree(&self) -> NixosTree {
        self.ports.tree()
    }
}

/// Lance la `LoadJob` sur un thread de travail (elle doit être `Send`), puis
/// remet le résultat au backend : `on_loaded`, ou `on_load_failed` si la
/// tâche échoue ou si `on_loaded` renvoie une erreur (spec §4.3).
pub fn load<B: PanelBackend>(backend: &mut B) -> Result<(), String> {
    let job = backend.load_job();
    let result = std::thread::spawn(job)
        .join()
        .map_err(|e| format!("load_job panicked: {}", panic_message(&*e)))?;
    match result {
        Ok(loaded) => {
            if let Err(e) = backend.on_loaded(loaded) {
                backend.on_load_failed(e);
            }
        }
        Err(e) => backend.on_load_failed(e),
    }
    Ok(())
}

/// Texte d'un panic.
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}
