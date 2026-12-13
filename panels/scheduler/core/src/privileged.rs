//! Actions root du panneau (§4.4, §5.6) : `SetBootScheduler` et
//! `ClearBootScheduler`, **immédiates**. Elles absorbent `glf-scx-boot` : même
//! fichier (`/var/lib/glf-scx/config.toml`), même format, mêmes validations
//! (liste fermée des ordonnanceurs, numéros de mode).
//!
//! Forme JSON des actions (refus de tout champ inconnu) :
//!
//! ```json
//! {"type":"set_boot_scheduler","scheduler":"scx_lavd","mode":"gaming"}
//! {"type":"clear_boot_scheduler"}
//! ```

use std::path::Path;

use glfos_panel_api::{
    ActionError, EventSink, Phase, PrivilegedAction, PrivilegedHandler, Refusal, RootSystem,
    SecretStore,
};
use serde::{Deserialize, Serialize};

use crate::shared::{is_offered, BootChoice, Mode, BOOT_FILE};
use crate::DESCRIPTOR;

/// Action telle que sérialisée dans le plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SchedulerAction {
    /// Enregistre l'ordonnanceur lancé au démarrage.
    SetBootScheduler {
        /// Ordonnanceur (liste fermée).
        scheduler: String,
        /// Mode, par son nom de ligne de commande (`gaming`, `powersave`…).
        mode: String,
    },
    /// Revient au défaut : supprime le fichier de démarrage.
    ClearBootScheduler,
}

impl SchedulerAction {
    /// Action d'enregistrement d'un choix.
    pub fn set(choice: &BootChoice) -> Self {
        SchedulerAction::SetBootScheduler {
            scheduler: choice.sched.clone(),
            mode: choice.mode.cli_name().to_owned(),
        }
    }

    /// Action de retour au défaut.
    pub fn clear() -> Self {
        SchedulerAction::ClearBootScheduler
    }

    /// Valeur JSON de l'action, pour `PanelPlan::actions`.
    pub fn to_value(&self) -> serde_json::Value {
        // Invariant : enum de chaînes, sérialisation infaillible.
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

/// Handler du panneau, confié au helper par le registre.
#[derive(Debug, Default, Clone, Copy)]
pub struct SchedulerHandler;

impl PrivilegedHandler for SchedulerHandler {
    fn panel_id(&self) -> &'static str {
        DESCRIPTOR.id
    }

    fn parse(
        &self,
        action: &serde_json::Value,
        _secrets: &SecretStore,
    ) -> Result<Box<dyn PrivilegedAction>, Refusal> {
        let refuse = |reason: String| Refusal::new(DESCRIPTOR.id, reason);
        let parsed: SchedulerAction = serde_json::from_value(action.clone())
            .map_err(|e| refuse(format!("unknown or malformed action: {e}")))?;
        // serde ignore les champs en trop sur une variante unité étiquetée : on
        // exige que l'action relue se resérialise à l'identique.
        if parsed.to_value() != *action {
            return Err(refuse(String::from("unexpected fields in action")));
        }
        match parsed {
            SchedulerAction::SetBootScheduler { scheduler, mode } => {
                let mode = Mode::from_cli_name(&mode)
                    .ok_or_else(|| refuse(format!("unknown mode {mode:?}")))?;
                if !is_offered(&scheduler) {
                    return Err(refuse(format!("unknown scheduler {scheduler:?}")));
                }
                Ok(Box::new(SetBoot(BootChoice {
                    sched: scheduler,
                    mode,
                })))
            }
            SchedulerAction::ClearBootScheduler => Ok(Box::new(ClearBoot)),
        }
    }
}

struct SetBoot(BootChoice);

impl PrivilegedAction for SetBoot {
    fn describe(&self) -> String {
        format!(
            "Start {} in {} mode at boot",
            self.0.sched,
            self.0.mode.cli_name()
        )
    }

    fn phase(&self) -> Phase {
        Phase::Immediate
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        log.log(&self.describe());
        let file = Path::new(BOOT_FILE);
        if let Some(dir) = file.parent() {
            sys.create_dir_all(dir, 0o755)?;
        }
        // Écriture atomique : `scx_loader` ne lit jamais un demi-fichier.
        sys.write_file(file, self.0.to_toml().as_bytes(), 0o644, None)
    }
}

struct ClearBoot;

impl PrivilegedAction for ClearBoot {
    fn describe(&self) -> String {
        String::from("Do not start a scheduler at boot")
    }

    fn phase(&self) -> Phase {
        Phase::Immediate
    }

    fn run(&self, sys: &dyn RootSystem, log: &mut dyn EventSink) -> Result<(), ActionError> {
        log.log(&self.describe());
        sys.remove_file(Path::new(BOOT_FILE))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::path::PathBuf;

    use glfos_panel_api::{CommandOutput, VecEventSink};

    use super::*;

    #[derive(Default)]
    struct FakeRoot {
        files: RefCell<BTreeMap<PathBuf, (Vec<u8>, u32)>>,
    }

    impl RootSystem for FakeRoot {
        fn dry_run(&self) -> bool {
            false
        }
        fn read_file(&self, path: &Path) -> Result<Option<Vec<u8>>, ActionError> {
            Ok(self.files.borrow().get(path).map(|(c, _)| c.clone()))
        }
        fn write_file(
            &self,
            path: &Path,
            contents: &[u8],
            mode: u32,
            _: Option<(u32, u32)>,
        ) -> Result<(), ActionError> {
            self.files
                .borrow_mut()
                .insert(path.to_path_buf(), (contents.to_vec(), mode));
            Ok(())
        }
        fn remove_file(&self, path: &Path) -> Result<(), ActionError> {
            self.files.borrow_mut().remove(path);
            Ok(())
        }
        fn create_dir_all(&self, _: &Path, _: u32) -> Result<(), ActionError> {
            Ok(())
        }
        fn run(
            &self,
            _: &Path,
            _: &[OsString],
            _: Option<&[u8]>,
        ) -> Result<CommandOutput, ActionError> {
            Err(ActionError::NotImplemented("run"))
        }
        fn resolve(&self, path: &Path) -> PathBuf {
            path.to_path_buf()
        }
    }

    fn parse(value: serde_json::Value) -> Result<Box<dyn PrivilegedAction>, Refusal> {
        SchedulerHandler.parse(&value, &SecretStore::default())
    }

    #[test]
    fn set_writes_the_boot_file() {
        let action = parse(
            serde_json::json!({"type": "set_boot_scheduler", "scheduler": "scx_lavd", "mode": "gaming"}),
        )
        .unwrap();
        assert_eq!(action.phase(), Phase::Immediate);
        let root = FakeRoot::default();
        action.run(&root, &mut VecEventSink::default()).unwrap();
        let files = root.files.borrow();
        let (content, mode) = files.get(Path::new(BOOT_FILE)).unwrap();
        assert_eq!(*mode, 0o644);
        assert_eq!(
            BootChoice::parse(std::str::from_utf8(content).unwrap()),
            Some(BootChoice {
                sched: "scx_lavd".into(),
                mode: Mode::Gaming
            })
        );
    }

    #[test]
    fn clear_removes_the_file_and_is_idempotent() {
        let root = FakeRoot::default();
        root.write_file(Path::new(BOOT_FILE), b"x", 0o644, None)
            .unwrap();
        let action = parse(serde_json::json!({"type": "clear_boot_scheduler"})).unwrap();
        action.run(&root, &mut VecEventSink::default()).unwrap();
        action.run(&root, &mut VecEventSink::default()).unwrap();
        assert!(root.files.borrow().is_empty());
    }

    #[test]
    fn anything_unknown_is_refused() {
        for value in [
            serde_json::json!({"type": "set_boot_scheduler", "scheduler": "scx_evil", "mode": "auto"}),
            serde_json::json!({"type": "set_boot_scheduler", "scheduler": "scx_lavd", "mode": "turbo"}),
            serde_json::json!({"type": "set_boot_scheduler", "scheduler": "scx_lavd", "mode": "Gaming"}),
            serde_json::json!({"type": "set_boot_scheduler", "scheduler": "scx_lavd"}),
            serde_json::json!({"type": "clear_boot_scheduler", "extra": 1}),
            serde_json::json!({"type": "format_disk"}),
            serde_json::json!("clear"),
        ] {
            assert!(parse(value.clone()).is_err(), "{value}");
        }
    }

    #[test]
    fn actions_round_trip_through_json() {
        let choice = BootChoice {
            sched: "scx_cosmos".into(),
            mode: Mode::LowLatency,
        };
        let action = SchedulerAction::set(&choice);
        assert!(parse(action.to_value()).is_ok());
        assert!(parse(SchedulerAction::clear().to_value()).is_ok());
    }
}
