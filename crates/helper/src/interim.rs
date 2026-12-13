//! Adaptateurs **provisoires** du helper, en attendant la fusion des
//! branches `impl-01` (`glfos-nix`) et `impl-02` (`glfos-system`).
//!
//! | Ici | Remplacé par |
//! |---|---|
//! | [`CliNix`] | `glfos_system::nix_eval::NixCli` |
//! | [`ProcLocksMonitor`] | `glfos_system::update_monitor::GlfUpdateMonitor` |
//! | [`UnavailableEditor`] | adaptateur de `NixEditor` au-dessus de `glfos-nix` |
//! | [`crate::strict_fs::StrictFs`] | `glfos_system::fs::LocalFileSystem::strict()` |
//!
//! Tant que [`UnavailableEditor`] est en place, un plan qui ajoute l'import
//! `./GLF-Apps`, édite une région ou écrit dans `GLF-Apps/` est refusé :
//! le helper ne fait jamais d'édition Nix approximative en root.

use std::path::{Path, PathBuf};
use std::time::Duration;

use glfos_core::contract::{NixEvaluator, PortError, RunningUpdate, UpdateMonitor, UpdateStatus};
use glfos_core::usecase::NixEditor;

use crate::host::{Host, SysHost};

/// `nix-instantiate` fixé à la compilation (`package.nix`, REQ-IMPL-05-001).
pub const NIX_INSTANTIATE: &str = match option_env!("GLFOS_CC_NIX_INSTANTIATE") {
    Some(p) => p,
    None => "/run/current-system/sw/bin/nix-instantiate",
};
/// `nix` fixé à la compilation.
pub const NIX: &str = match option_env!("GLFOS_CC_NIX") {
    Some(p) => p,
    None => "/run/current-system/sw/bin/nix",
};

/// Nix en ligne de commande (programmes par chemin absolu, délai maximal).
#[derive(Debug, Clone)]
pub struct CliNix {
    host: SysHost,
}

impl CliNix {
    /// Nouvel évaluateur.
    pub fn new(host: SysHost) -> Self {
        CliNix { host }
    }

    fn run(
        &self,
        program: &str,
        args: &[&str],
        stdin: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<String, PortError> {
        let args: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
        let out = self
            .host
            .run_capture(Path::new(program), &args, stdin, timeout)?;
        if out.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let tail: String = stderr
                .chars()
                .rev()
                .take(4000)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            Err(PortError::Parse {
                what: program.to_owned(),
                message: tail,
            })
        }
    }
}

impl NixEvaluator for CliNix {
    fn parse_check(&self, source: &str) -> Result<(), PortError> {
        self.run(
            NIX_INSTANTIATE,
            &["--parse", "-"],
            Some(source.as_bytes()),
            Duration::from_secs(30),
        )
        .map(|_| ())
    }

    fn eval_json(&self, _: &str) -> Result<serde_json::Value, PortError> {
        Err(PortError::NotImplemented("eval_json (glfos-system)"))
    }

    fn toplevel_drv_path(
        &self,
        flake_dir: &Path,
        configuration: &str,
    ) -> Result<String, PortError> {
        let target = format!(
            "path:{}#nixosConfigurations.\"{configuration}\".config.system.build.toplevel.drvPath",
            flake_dir.display()
        );
        self.run(
            NIX,
            &[
                "--extra-experimental-features",
                "nix-command flakes",
                "eval",
                "--raw",
                "--no-write-lock-file",
                &target,
            ],
            None,
            Duration::from_secs(20 * 60),
        )
    }
}

/// glf-update tient-il son verrou ? `/proc/locks` + inode du fichier de
/// verrou, **sans jamais l'ouvrir** (§5.9).
#[derive(Debug, Clone)]
pub struct ProcLocksMonitor {
    /// `/run/lock/glf-update.lock`.
    pub lock: PathBuf,
    /// `/proc/locks`.
    pub proc_locks: PathBuf,
}

/// Vrai si `/proc/locks` (texte) contient un verrou sur l'inode `inode`.
pub fn locks_mention(proc_locks: &str, inode: u64) -> bool {
    proc_locks.lines().any(|line| {
        line.split_whitespace()
            .find(|f| f.matches(':').count() == 2)
            .and_then(|f| f.rsplit(':').next())
            .and_then(|i| i.parse::<u64>().ok())
            == Some(inode)
    })
}

impl UpdateMonitor for ProcLocksMonitor {
    fn lock_held(&self) -> Result<bool, PortError> {
        use std::os::unix::fs::MetadataExt;
        let inode = match std::fs::symlink_metadata(&self.lock) {
            Ok(m) => m.ino(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => {
                return Err(PortError::Io {
                    path: self.lock.clone(),
                    message: e.to_string(),
                })
            }
        };
        let locks = std::fs::read_to_string(&self.proc_locks).map_err(|e| PortError::Io {
            path: self.proc_locks.clone(),
            message: e.to_string(),
        })?;
        Ok(locks_mention(&locks, inode))
    }

    fn status(&self) -> Result<UpdateStatus, PortError> {
        Ok(UpdateStatus {
            running: self.lock_held()?.then(|| RunningUpdate {
                automatic: false,
                since: None,
                progress: vec![],
            }),
            next_automatic: None,
            last_result: None,
        })
    }
}

/// Édition Nix indisponible tant que `glfos-nix` n'est pas fusionnée.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableEditor;

const NO_EDITOR: &str = "Nix editing is not available in this build (glfos-nix not wired yet)";

impl NixEditor for UnavailableEditor {
    fn render_index(&self, _: &[String]) -> Result<String, String> {
        Err(NO_EDITOR.into())
    }
    fn has_import(&self, _: &str, _: &str) -> Result<bool, String> {
        Err(NO_EDITOR.into())
    }
    fn add_import(&self, _: &str, _: &str) -> Result<String, String> {
        Err(NO_EDITOR.into())
    }
    fn remove_import(&self, _: &str, _: &str) -> Result<String, String> {
        Err(NO_EDITOR.into())
    }
    fn replace_region(&self, _: &str, _: &str, _: &str) -> Result<String, String> {
        Err(NO_EDITOR.into())
    }
    fn remove_block(&self, _: &str, _: &str) -> Result<String, String> {
        Err(NO_EDITOR.into())
    }
    fn flake_configuration(&self, flake: &str) -> String {
        // Même règle que glf-update : première ligne qui contient
        // `nixosConfigurations.`, nom éventuellement entre guillemets.
        flake
            .lines()
            .find_map(|l| l.split("nixosConfigurations.").nth(1))
            .map(|rest| {
                let rest = rest.trim_start();
                match rest.strip_prefix('"') {
                    Some(q) => q.split('"').next().unwrap_or("").to_owned(),
                    None => rest
                        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
                        .next()
                        .unwrap_or("")
                        .to_owned(),
                }
            })
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "GLF-OS".to_owned())
    }
    fn flake_schema_supported(&self, _: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_locks_parsing() {
        let text = "1: FLOCK  ADVISORY  WRITE 4242 00:1a:9876 0 EOF\n2: POSIX  ADVISORY  READ 12 fd:01:55 0 EOF\n";
        assert!(locks_mention(text, 9876));
        assert!(locks_mention(text, 55));
        assert!(!locks_mention(text, 4242));
    }

    #[test]
    fn real_flock_is_seen() {
        let tmp = tempfile::tempdir().unwrap();
        let lock = tmp.path().join("glf-update.lock");
        let monitor = ProcLocksMonitor {
            lock: lock.clone(),
            proc_locks: PathBuf::from("/proc/locks"),
        };
        assert!(!monitor.lock_held().unwrap());
        let host = SysHost {
            journal_socket: PathBuf::from("/nonexistent"),
        };
        let guard = host.try_lock(&lock).unwrap();
        assert!(monitor.lock_held().unwrap());
        drop(guard);
        // Un fork concurrent peut garder le descripteur jusqu'à son exec.
        assert!((0..100).any(|_| {
            let free = !monitor.lock_held().unwrap();
            if !free {
                std::thread::sleep(Duration::from_millis(10));
            }
            free
        }));
    }

    #[test]
    fn configuration_name() {
        let e = UnavailableEditor;
        assert_eq!(
            e.flake_configuration("x\n  nixosConfigurations.\"GLF-OS\" = y;\n"),
            "GLF-OS"
        );
        assert_eq!(e.flake_configuration("nixosConfigurations.box = y;"), "box");
        assert_eq!(e.flake_configuration("{ }"), "GLF-OS");
    }
}
