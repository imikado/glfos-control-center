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

/// Plafond de la sortie standard de `smbclient` (1 Mio).
pub const STDOUT_MAX: usize = 1 << 20;
/// Plafond de la sortie d'erreur gardée (le reste est lu puis jeté).
const STDERR_MAX: usize = 64 << 10;

/// Lit `pipe` jusqu'à la fin en gardant au plus `max` octets, décodés avec
/// `from_utf8_lossy` (un octet invalide n'efface pas les autres lignes, BUG-QA-03-006).
/// Le reste est lu et jeté, pour que le programme ne se bloque pas sur un tube
/// plein avant le délai. Vrai en second si la sortie dépasse `max`.
fn read_bounded(pipe: &mut impl Read, max: usize) -> (String, bool) {
    let mut kept = Vec::new();
    let _ = pipe.by_ref().take(max as u64 + 1).read_to_end(&mut kept);
    let over = kept.len() > max;
    kept.truncate(max);
    if over {
        let _ = std::io::copy(pipe, &mut std::io::sink());
    }
    (String::from_utf8_lossy(&kept).into_owned(), over)
}

fn drain(
    mut pipe: impl Read + Send + 'static,
    max: usize,
) -> std::thread::JoinHandle<(String, bool)> {
    std::thread::spawn(move || read_bounded(&mut pipe, max))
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
        let out = child.stdout.take().map(|p| drain(p, STDOUT_MAX));
        let err = child.stderr.take().map(|p| drain(p, STDERR_MAX));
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
        let (stdout, too_long) = out.and_then(|h| h.join().ok()).unwrap_or_default();
        let (stderr, _) = err.and_then(|h| h.join().ok()).unwrap_or_default();
        if status.success() {
            if too_long {
                return Err(ListError::Failed("the share list is too long".into()));
            }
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

#[cfg(test)]
mod regressions {
    use super::*;

    /// BUG-QA-03-006 : un octet invalide n'efface pas les autres lignes.
    #[test]
    fn invalid_utf8_is_read_leniently() {
        let mut bytes: &[u8] = b"Disk|ok|c\nDisk|bad\xff\xfename|c\nDisk|fin|c\n";
        let (text, over) = read_bounded(&mut bytes, STDOUT_MAX);
        assert!(!over);
        assert_eq!(parse_smbclient_listing(&text).len(), 3);
    }

    /// BUG-QA-03-006 : la lecture est bornée, le reste est jeté.
    #[test]
    fn the_output_is_capped() {
        let mut data = std::io::repeat(b'x').take(10_000);
        let (text, over) = read_bounded(&mut data, 100);
        assert!(over);
        assert_eq!(text.len(), 100);
        let mut small: &[u8] = b"abc";
        assert_eq!(read_bounded(&mut small, 100), ("abc".to_owned(), false));
    }
}
