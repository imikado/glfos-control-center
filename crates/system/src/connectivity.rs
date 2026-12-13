//! Test de connexion avant d'appliquer (spec §5.5, §5.8).
//!
//! glf-update 1.5.0 attend Internet jusqu'à 10 minutes, même en
//! `--apply-config` ; l'interface teste donc la connexion avant de demander
//! le mot de passe, et prévient l'utilisateur.
//!
//! Le test ouvre une connexion TCP vers le serveur que glf-update interroge
//! (`cache.nixos.org:443`, voir `CONNECTIVITY_CHECK_URL` de glf-update), avec
//! un délai total : résolution DNS comprise (faite dans un thread, la
//! résolution de la bibliothèque standard n'ayant pas de délai). Aucune
//! donnée n'est envoyée.
//!
//! **Bloquant** (jusqu'au délai) : à appeler hors du thread GTK (§7).

use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// Hôte testé par défaut : celui de `CONNECTIVITY_CHECK_URL` de glf-update 1.5.0.
pub const DEFAULT_HOST: &str = "cache.nixos.org";
/// Port testé par défaut (HTTPS).
pub const DEFAULT_PORT: u16 = 443;
/// Délai total par défaut.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// Résultat du test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connectivity {
    /// Le serveur répond.
    Online,
    /// Pas de connexion ; raison lisible (en anglais, pour le journal).
    Offline(String),
}

impl Connectivity {
    /// Vrai si en ligne.
    pub fn is_online(&self) -> bool {
        matches!(self, Connectivity::Online)
    }
}

/// Testeur de connexion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectivityChecker {
    host: String,
    port: u16,
    timeout: Duration,
}

impl Default for ConnectivityChecker {
    fn default() -> Self {
        ConnectivityChecker::new(DEFAULT_HOST, DEFAULT_PORT, DEFAULT_TIMEOUT)
    }
}

impl ConnectivityChecker {
    /// Testeur vers `host:port` avec un délai total.
    pub fn new(host: impl Into<String>, port: u16, timeout: Duration) -> Self {
        ConnectivityChecker {
            host: host.into(),
            port,
            timeout,
        }
    }

    /// Teste la connexion.
    pub fn check(&self) -> Connectivity {
        let deadline = Instant::now() + self.timeout;
        let (tx, rx) = mpsc::channel();
        let target = (self.host.clone(), self.port);
        // Le thread de résolution peut survivre au délai : il se termine seul.
        thread::spawn(move || {
            let _ = tx.send(target.to_socket_addrs().map(|a| a.collect::<Vec<_>>()));
        });
        let addrs: Vec<SocketAddr> = match rx.recv_timeout(self.timeout) {
            Ok(Ok(addrs)) if !addrs.is_empty() => addrs,
            Ok(Ok(_)) => return Connectivity::Offline(format!("{}: no address", self.host)),
            Ok(Err(e)) => return Connectivity::Offline(format!("{}: {e}", self.host)),
            Err(_) => return Connectivity::Offline(format!("{}: DNS timed out", self.host)),
        };
        let mut last_error = String::from("no address tried");
        for addr in addrs {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Connectivity::Offline(format!("{}: timed out", self.host));
            }
            match TcpStream::connect_timeout(&addr, left) {
                Ok(_) => return Connectivity::Online,
                Err(e) => last_error = format!("{addr}: {e}"),
            }
        }
        Connectivity::Offline(last_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn local_listener_is_online() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let checker = ConnectivityChecker::new("127.0.0.1", port, Duration::from_secs(2));
        assert!(checker.check().is_online());
    }

    #[test]
    fn closed_port_is_offline() {
        // Port réservé (tcpmux, < 1024) : aucun test ne peut l'obtenir via un
        // bind éphémère, et personne n'y écoute : refus de connexion certain.
        let port = 1;
        let checker = ConnectivityChecker::new("127.0.0.1", port, Duration::from_secs(2));
        assert!(matches!(checker.check(), Connectivity::Offline(_)));
    }

    #[test]
    fn default_targets_glf_update_server() {
        let checker = ConnectivityChecker::default();
        assert_eq!(checker.host, "cache.nixos.org");
        assert_eq!(checker.port, 443);
    }
}
