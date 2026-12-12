//! Plan d'application : fusion des contributions de tous les panneaux (spec §5.1).

use std::collections::BTreeSet;

use glfos_panel_api::{is_valid_panel_id, FileOp, RebuildMode, SecretId};
use serde::{Deserialize, Serialize};

/// Plan d'application transmis au helper (spec §5.1, étape 2 ;
/// `docs/protocol/plan.md`).
///
/// Assemblé par `glfos_core::usecase` (IMPL-03) à partir des `Contribution`
/// des panneaux : panneaux triés par identifiant, mode de reconstruction le
/// plus fort. Le helper le **revalide entièrement** (§5.2).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyPlan {
    /// Mode retenu : le plus fort des contributions (§5.4).
    pub rebuild: RebuildMode,
    /// Opérations du socle, hors panneaux : `customConfig/GLF-Apps/default.nix`
    /// (généré depuis le registre) et ligne d'import `./GLF-Apps` dans
    /// `customConfig/default.nix` (§4.6).
    #[serde(default)]
    pub wiring: Vec<FileOp>,
    /// Contribution de chaque panneau modifié.
    #[serde(default)]
    pub panels: Vec<PanelPlan>,
    /// Identifiants des secrets qui suivent le plan sur l'entrée standard
    /// (§5.2). Le helper exige exactement ces secrets, ni plus ni moins.
    #[serde(default)]
    pub secrets: Vec<SecretId>,
}

/// Part d'un panneau dans le plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelPlan {
    /// Identifiant du panneau émetteur (`PanelDescriptor::id`).
    pub panel: String,
    /// `data_version` du panneau côté interface ; le helper refuse un plan
    /// dont la version diffère de celle du panneau compilé avec lui (§8.8).
    pub data_version: u32,
    /// Opérations sur fichiers (y compris migrations).
    #[serde(default)]
    pub files: Vec<FileOp>,
    /// Actions root, confiées au `PrivilegedHandler` du panneau.
    #[serde(default)]
    pub actions: Vec<serde_json::Value>,
}

/// Limites du plan, vérifiées avant tout traitement (spec §5.8 « Limites »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanLimits {
    /// Taille maximale de la ligne JSON du plan, en octets.
    pub max_plan_bytes: usize,
    /// Nombre maximal de panneaux.
    pub max_panels: usize,
    /// Nombre maximal d'opérations sur fichiers (socle et panneaux).
    pub max_file_ops: usize,
    /// Nombre maximal d'actions root.
    pub max_actions: usize,
    /// Nombre maximal de secrets.
    pub max_secrets: usize,
    /// Taille maximale de la valeur d'un secret, en octets.
    pub max_secret_bytes: usize,
}

impl PlanLimits {
    /// Limites du protocole v1 : plan ≤ 1 Mio (§5.8).
    pub const DEFAULT: PlanLimits = PlanLimits {
        max_plan_bytes: 1024 * 1024,
        max_panels: 64,
        max_file_ops: 512,
        max_actions: 128,
        max_secrets: 64,
        max_secret_bytes: 4096,
    };
}

impl Default for PlanLimits {
    fn default() -> Self {
        PlanLimits::DEFAULT
    }
}

/// Plan mal formé (avant même la liste blanche et les handlers).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    /// Une limite de §5.8 est dépassée.
    #[error("plan too large: {0}")]
    TooLarge(&'static str),
    /// Identifiant de panneau mal formé.
    #[error("invalid panel id {0:?}")]
    InvalidPanelId(String),
    /// Panneau présent deux fois.
    #[error("panel {0:?} appears twice in the plan")]
    DuplicatePanel(String),
    /// Secret déclaré deux fois.
    #[error("secret {0:?} declared twice")]
    DuplicateSecret(String),
    /// Plan vide : rien à appliquer.
    #[error("empty plan")]
    Empty,
    /// Un plan d'action immédiate ne doit contenir ni fichier ni reconstruction (§5.6).
    #[error("an immediate plan must not contain file operations nor a rebuild")]
    NotImmediate,
}

impl ApplyPlan {
    /// Nombre total d'opérations sur fichiers.
    pub fn file_op_count(&self) -> usize {
        self.wiring.len() + self.panels.iter().map(|p| p.files.len()).sum::<usize>()
    }

    /// Nombre total d'actions root.
    pub fn action_count(&self) -> usize {
        self.panels.iter().map(|p| p.actions.len()).sum()
    }

    /// Vrai si le plan ne demande rien.
    pub fn is_empty(&self) -> bool {
        self.file_op_count() == 0 && self.action_count() == 0 && self.rebuild == RebuildMode::None
    }

    /// Toutes les opérations sur fichiers, socle d'abord, puis par panneau.
    pub fn all_file_ops(&self) -> impl Iterator<Item = &FileOp> {
        self.wiring
            .iter()
            .chain(self.panels.iter().flat_map(|p| p.files.iter()))
    }

    /// Vérifie la forme du plan : limites, identifiants de panneaux valides et
    /// uniques, secrets uniques, plan non vide. Fonction pure, utilisée par
    /// l'interface avant l'envoi et par le helper à la réception.
    pub fn check_shape(&self, limits: &PlanLimits) -> Result<(), PlanError> {
        if self.panels.len() > limits.max_panels {
            return Err(PlanError::TooLarge("too many panels"));
        }
        if self.file_op_count() > limits.max_file_ops {
            return Err(PlanError::TooLarge("too many file operations"));
        }
        if self.action_count() > limits.max_actions {
            return Err(PlanError::TooLarge("too many actions"));
        }
        if self.secrets.len() > limits.max_secrets {
            return Err(PlanError::TooLarge("too many secrets"));
        }
        let mut panels = BTreeSet::new();
        for panel in &self.panels {
            if !is_valid_panel_id(&panel.panel) {
                return Err(PlanError::InvalidPanelId(panel.panel.clone()));
            }
            if !panels.insert(panel.panel.as_str()) {
                return Err(PlanError::DuplicatePanel(panel.panel.clone()));
            }
        }
        let mut secrets = BTreeSet::new();
        for secret in &self.secrets {
            if !secrets.insert(secret) {
                return Err(PlanError::DuplicateSecret(secret.to_string()));
            }
        }
        if self.is_empty() {
            return Err(PlanError::Empty);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_panel_api::{ExpectedFile, NixosPath};

    fn write(path: &str) -> FileOp {
        FileOp::Write {
            path: NixosPath::new(path).unwrap(),
            content: "{ }\n".into(),
            expected: ExpectedFile::Absent,
        }
    }

    fn plan() -> ApplyPlan {
        ApplyPlan {
            rebuild: RebuildMode::Switch,
            wiring: vec![write("customConfig/GLF-Apps/default.nix")],
            panels: vec![PanelPlan {
                panel: "demo".into(),
                data_version: 1,
                files: vec![write("customConfig/GLF-Apps/demo/demo.nix")],
                actions: vec![],
            }],
            secrets: vec![],
        }
    }

    #[test]
    fn valid_plan() {
        let plan = plan();
        assert_eq!(plan.file_op_count(), 2);
        assert_eq!(plan.all_file_ops().count(), 2);
        assert!(plan.check_shape(&PlanLimits::DEFAULT).is_ok());
    }

    #[test]
    fn shape_errors() {
        assert_eq!(
            ApplyPlan::default().check_shape(&PlanLimits::DEFAULT),
            Err(PlanError::Empty)
        );
        let mut dup = plan();
        dup.panels.push(dup.panels[0].clone());
        assert!(matches!(
            dup.check_shape(&PlanLimits::DEFAULT),
            Err(PlanError::DuplicatePanel(_))
        ));
        let mut bad = plan();
        bad.panels[0].panel = "../x".into();
        assert!(matches!(
            bad.check_shape(&PlanLimits::DEFAULT),
            Err(PlanError::InvalidPanelId(_))
        ));
        let limits = PlanLimits {
            max_file_ops: 1,
            ..PlanLimits::DEFAULT
        };
        assert!(matches!(
            plan().check_shape(&limits),
            Err(PlanError::TooLarge(_))
        ));
    }

    #[test]
    fn unknown_fields_are_refused() {
        let mut json = serde_json::to_value(plan()).unwrap();
        json["run_as"] = "root".into();
        assert!(serde_json::from_value::<ApplyPlan>(json).is_err());
    }
}
