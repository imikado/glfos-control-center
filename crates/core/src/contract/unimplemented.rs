use std::path::Path;
use std::time::SystemTime;

use glfos_panel_api::{EventSink, Secret};

use super::*;
use crate::entity::ApplyRequest;

/// Adaptateur qui implémente tous les ports en renvoyant
/// [`PortError::NotImplemented`] (sauf [`Clock`], qui lit l'horloge système).
///
/// Sert aux squelettes de la vague 0 et aux tests qui n'ont besoin que de
/// quelques ports.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unimplemented;

const NI: PortError = PortError::NotImplemented("port adapter");

impl FileSystem for Unimplemented {
    fn read(&self, _: &Path) -> Result<Option<Vec<u8>>, PortError> {
        Err(NI)
    }
    fn metadata(&self, _: &Path) -> Result<Option<FileInfo>, PortError> {
        Err(NI)
    }
    fn list_dir(&self, _: &Path) -> Result<Vec<String>, PortError> {
        Err(NI)
    }
    fn write_atomic(&self, _: &Path, _: &[u8], _: u32) -> Result<(), PortError> {
        Err(NI)
    }
    fn remove_file(&self, _: &Path) -> Result<(), PortError> {
        Err(NI)
    }
    fn create_dir_all(&self, _: &Path, _: u32) -> Result<(), PortError> {
        Err(NI)
    }
}

impl NixEvaluator for Unimplemented {
    fn parse_check(&self, _: &str) -> Result<(), PortError> {
        Err(NI)
    }
    fn eval_json(&self, _: &str) -> Result<serde_json::Value, PortError> {
        Err(NI)
    }
    fn toplevel_drv_path(&self, _: &Path, _: &str) -> Result<String, PortError> {
        Err(NI)
    }
}

impl NixFormatter for Unimplemented {
    fn is_available(&self) -> bool {
        false
    }
    fn format(&self, _: &str) -> Result<String, PortError> {
        Err(NI)
    }
}

impl PrivilegedExecutor for Unimplemented {
    fn execute(
        &self,
        _: &ApplyRequest,
        _: &[Secret],
        _: ExecutionOptions,
        _: &mut dyn EventSink,
    ) -> Result<ExecutionOutcome, PortError> {
        Err(NI)
    }
}

impl SystemUsers for Unimplemented {
    fn users(&self) -> Result<Vec<UserAccount>, PortError> {
        Err(NI)
    }
    fn groups(&self) -> Result<Vec<UserGroup>, PortError> {
        Err(NI)
    }
    fn current_user(&self) -> Result<UserAccount, PortError> {
        Err(NI)
    }
}

impl DesktopEnv for Unimplemented {
    fn desktop(&self) -> Desktop {
        Desktop::Unknown
    }
    fn add_bookmark(&self, _: &str, _: &str) -> Result<(), PortError> {
        Err(NI)
    }
    fn remove_bookmark(&self, _: &str) -> Result<(), PortError> {
        Err(NI)
    }
    fn add_desktop_shortcut(&self, _: &str, _: &str) -> Result<(), PortError> {
        Err(NI)
    }
    fn remove_desktop_shortcut(&self, _: &str) -> Result<(), PortError> {
        Err(NI)
    }
}

impl Clock for Unimplemented {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

impl UpdateMonitor for Unimplemented {
    fn lock_held(&self) -> Result<bool, PortError> {
        Err(NI)
    }
    fn status(&self) -> Result<UpdateStatus, PortError> {
        Err(NI)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::SystemPaths;

    #[test]
    fn every_port_reports_not_implemented() {
        let ports = Ports::unimplemented(SystemPaths::system());
        assert_eq!(ports.fs.read(Path::new("/x")), Err(NI));
        assert_eq!(ports.nix.parse_check("{ }"), Err(NI));
        assert!(!ports.formatter.is_available());
        assert_eq!(ports.users.users(), Err(NI));
        assert_eq!(ports.desktop.desktop(), Desktop::Unknown);
        assert_eq!(ports.updates.lock_held(), Err(NI));
        assert!(format!("{ports:?}").contains("Ports"));
    }
}
