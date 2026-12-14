//! Infrastructure de la fonctionnalité `discovery` : mDNS (`mdns-sd`),
//! `smbclient -L`, et doublures du mode `--demo`. Chaque appel a un délai
//! maximal et se lance hors du thread GTK.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
// Adaptateurs : processus et réseau sont leur raison d'être (clippy.toml).

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use secrecy::ExposeSecret;

use super::domain::{
    classify_smbclient_error, parse_smbclient_listing, Auth, HostBrowser, ListError, SambaHost,
    ShareLister,
};

/// Type de service mDNS des serveurs SMB.
pub const SMB_SERVICE: &str = "_smb._tcp.local.";
/// Durée d'écoute des annonces mDNS.
pub const BROWSE_TIME: Duration = Duration::from_secs(3);
/// Délai maximal de `smbclient -L`.
pub const LIST_TIMEOUT: Duration = Duration::from_secs(15);

/// Découverte mDNS (pas de démon Avahi nécessaire).
#[derive(Debug, Default)]
pub struct MdnsBrowser;

impl HostBrowser for MdnsBrowser {
    fn discover(&self) -> Result<Vec<SambaHost>, ListError> {
        let daemon =
            mdns_sd::ServiceDaemon::new().map_err(|e| ListError::Unavailable(e.to_string()))?;
        let receiver = daemon
            .browse(SMB_SERVICE)
            .map_err(|e| ListError::Failed(e.to_string()))?;
        let deadline = Instant::now() + BROWSE_TIME;
        let mut hosts: Vec<SambaHost> = Vec::new();
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Ok(event) = receiver.recv_timeout(left) else {
                break;
            };
            if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
                let hostname = info.get_hostname().trim_end_matches('.').to_owned();
                let v4 = info.get_addresses_v4().into_iter().next();
                let address = v4.map_or_else(|| hostname.clone(), |a| a.to_string());
                let fullname = info.get_fullname();
                let name = fullname
                    .strip_suffix(&format!(".{SMB_SERVICE}"))
                    .unwrap_or(fullname)
                    .to_owned();
                let host = SambaHost {
                    name,
                    hostname: if hostname.is_empty() {
                        address.clone()
                    } else {
                        hostname
                    },
                    address,
                };
                if !host.address.is_empty() && !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
        }
        let _ = daemon.shutdown();
        Ok(hosts)
    }
}

/// `smbclient -L <hôte> -g` ; le mot de passe passe par la variable
/// d'environnement `PASSWD` du processus fils, jamais par un argument
/// (visible dans `/proc`).
#[derive(Debug, Clone)]
pub struct SmbclientLister {
    program: std::path::PathBuf,
}

impl SmbclientLister {
    /// Programme explicite.
    pub fn new(program: impl Into<std::path::PathBuf>) -> Self {
        SmbclientLister {
            program: program.into(),
        }
    }

    /// `GLFOS_CC_SMBCLIENT`, sinon le `smbclient` du système (jamais `PATH`).
    pub fn from_env() -> Self {
        let program = std::env::var_os("GLFOS_CC_SMBCLIENT")
            .map_or_else(|| "/run/current-system/sw/bin/smbclient".into(), Into::into);
        SmbclientLister { program }
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = pipe.read_to_string(&mut text);
        text
    })
}

impl ShareLister for SmbclientLister {
    fn list(&self, host: &str, auth: Option<&Auth>) -> Result<Vec<String>, ListError> {
        if host.is_empty() || host.starts_with('-') || host.chars().any(char::is_whitespace) {
            return Err(ListError::Failed("invalid host".into()));
        }
        let mut command = Command::new(&self.program);
        command
            .args(["-L", host, "-g", "--timeout=10"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_remove("PASSWD");
        match auth {
            Some(auth) => {
                command.arg("-U").arg(&auth.username);
                if !auth.workgroup.is_empty() {
                    command.arg("-W").arg(&auth.workgroup);
                }
                command.env("PASSWD", auth.password.expose_secret());
            }
            None => {
                command.arg("-N");
            }
        }
        let mut child = command.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ListError::Unavailable("smbclient".into())
            } else {
                ListError::Failed(e.to_string())
            }
        })?;
        let out = child.stdout.take().map(drain);
        let err = child.stderr.take().map(drain);
        let deadline = Instant::now() + LIST_TIMEOUT;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ListError::Timeout);
                }
                Err(e) => return Err(ListError::Failed(e.to_string())),
            }
        };
        let stdout = out.and_then(|h| h.join().ok()).unwrap_or_default();
        let stderr = err.and_then(|h| h.join().ok()).unwrap_or_default();
        if status.success() {
            Ok(parse_smbclient_listing(&stdout))
        } else {
            Err(classify_smbclient_error(&format!("{stderr}\n{stdout}")))
        }
    }
}

/// Serveurs factices du mode `--demo`.
#[derive(Debug, Default)]
pub struct DemoBrowser;

impl HostBrowser for DemoBrowser {
    fn discover(&self) -> Result<Vec<SambaHost>, ListError> {
        let host = |name: &str, address: &str| SambaHost {
            name: name.into(),
            hostname: format!("{name}.local"),
            address: address.into(),
        };
        Ok(vec![
            host("nas-salon", "192.0.2.10"),
            host("Médiathèque", "192.0.2.11"),
        ])
    }
}

/// Partages factices du mode `--demo` ; `locked` exige des identifiants.
#[derive(Debug, Default)]
pub struct DemoLister;

impl ShareLister for DemoLister {
    fn list(&self, host: &str, auth: Option<&Auth>) -> Result<Vec<String>, ListError> {
        match (host, auth) {
            ("192.0.2.11", None) => Err(ListError::AccessDenied),
            ("192.0.2.99", _) => Err(ListError::Unreachable),
            _ => Ok(vec![
                "Photos".into(),
                "Musique é".into(),
                "backup".into(),
                "IPC$".into(),
            ]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_smbclient_is_unavailable_not_a_crash() {
        let lister = SmbclientLister::new("/nonexistent/smbclient");
        assert!(matches!(
            lister.list("nas", None),
            Err(ListError::Unavailable(_))
        ));
    }

    #[test]
    fn dangerous_host_names_are_refused() {
        let lister = SmbclientLister::new("/nonexistent/smbclient");
        for host in ["", "-N", "a b"] {
            assert!(
                matches!(lister.list(host, None), Err(ListError::Failed(_))),
                "{host}"
            );
        }
    }
}
