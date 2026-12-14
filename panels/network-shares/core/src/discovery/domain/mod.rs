//! Domaine de la fonctionnalité `discovery` : serveurs Samba du réseau
//! (mDNS) et partages d'un serveur (`smbclient -L`), derrière deux ports.
//! **Sans E/S.** Porté de `network_discovery_domain.py`.

use secrecy::{ExposeSecret, SecretString};

use crate::shared::CredentialsContent;

/// Serveur Samba découvert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SambaHost {
    /// Nom d'annonce.
    pub name: String,
    /// Nom d'hôte.
    pub hostname: String,
    /// Adresse à utiliser.
    pub address: String,
}

/// Pourquoi la liste des partages n'a pas pu être obtenue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListError {
    /// Identifiants manquants ou refusés.
    AccessDenied,
    /// Serveur injoignable.
    Unreachable,
    /// Délai maximal dépassé.
    Timeout,
    /// `smbclient` ou la découverte n'est pas disponible.
    Unavailable(String),
    /// Autre échec.
    Failed(String),
}

/// Identifiants saisis pour lister les partages.
pub struct Auth {
    /// Utilisateur (`DOMAINE\utilisateur` accepté à la saisie, déjà séparé ici).
    pub username: String,
    /// Mot de passe.
    pub password: SecretString,
    /// Domaine ou groupe de travail.
    pub workgroup: String,
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Auth")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

/// Port : découverte des serveurs (mDNS), avec délai maximal.
pub trait HostBrowser: Send + Sync {
    /// Serveurs annoncés sur le réseau local.
    fn discover(&self) -> Result<Vec<SambaHost>, ListError>;
}

/// Port : liste des partages disque d'un serveur, avec délai maximal.
pub trait ShareLister: Send + Sync {
    /// Noms bruts des partages (le domaine filtre et trie).
    fn list(&self, host: &str, auth: Option<&Auth>) -> Result<Vec<String>, ListError>;
}

/// Serveurs triés par nom, sans tenir compte de la casse.
pub fn sort_hosts(mut hosts: Vec<SambaHost>) -> Vec<SambaHost> {
    hosts.sort_by_key(|h| h.name.to_lowercase());
    hosts
}

/// Partages visibles : sans doublon, sans partage administratif (`IPC$`,
/// `admin$`), triés sans tenir compte de la casse.
pub fn visible_shares(shares: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for share in shares {
        if !share.is_empty() && !share.ends_with('$') && !out.contains(&share) {
            out.push(share);
        }
    }
    out.sort_by_key(|s| s.to_lowercase());
    out
}

/// Identifiants à utiliser : ceux saisis, sinon ceux du fichier, sinon
/// anonyme. `DOMAINE\utilisateur` est séparé.
pub fn resolve_auth(
    username: &str,
    password: SecretString,
    file_content: Option<&str>,
) -> Option<Auth> {
    let (mut user, mut pass, mut workgroup) = (username.trim().to_owned(), password, String::new());
    if user.is_empty() {
        let content = CredentialsContent::parse(file_content?);
        user = content.username;
        pass = SecretString::from(content.password);
        workgroup = content.domain;
    }
    if user.is_empty() {
        return None;
    }
    if let Some((domain, name)) = user.clone().split_once('\\') {
        workgroup = domain.to_owned();
        user = name.to_owned();
    }
    Some(Auth {
        username: user,
        password: pass,
        workgroup,
    })
}

/// `//hôte/partage/sous` → (`hôte`, `partage/sous`) ; vides si l'adresse
/// n'est pas de la forme `//…`.
pub fn split_remote_address(address: &str) -> (String, String) {
    let value = address.trim();
    let Some(rest) = value.strip_prefix("//") else {
        return (String::new(), String::new());
    };
    let (host, share) = rest.split_once('/').unwrap_or((rest, ""));
    (host.to_owned(), share.to_owned())
}

/// `hôte` + `partage` → `//hôte/partage`.
pub fn build_remote_address(host: &str, share: &str) -> String {
    format!(
        "//{}/{}",
        host.trim().trim_matches('/'),
        share.trim().trim_matches('/')
    )
}

/// Partages disque d'une sortie `smbclient -L -g` (`Disk|nom|commentaire`).
pub fn parse_smbclient_listing(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '|');
            (parts.next()? == "Disk").then(|| parts.next().map(str::to_owned))?
        })
        .collect()
}

/// Classe un message d'erreur de `smbclient`.
pub fn classify_smbclient_error(stderr: &str) -> ListError {
    let text = stderr.to_ascii_uppercase();
    if [
        "LOGON_FAILURE",
        "ACCESS_DENIED",
        "ACCOUNT_DISABLED",
        "PASSWORD_EXPIRED",
    ]
    .iter()
    .any(|s| text.contains(s))
    {
        ListError::AccessDenied
    } else if [
        "HOST_UNREACHABLE",
        "CONNECTION_REFUSED",
        "UNREACHABLE",
        "BAD_NETWORK_NAME",
        "CONNECTION FAILED",
        "IO_TIMEOUT",
    ]
    .iter()
    .any(|s| text.contains(s))
    {
        ListError::Unreachable
    } else {
        ListError::Failed(stderr.lines().next().unwrap_or("").to_owned())
    }
}

/// Liste les partages visibles d'un serveur. Les identifiants saisis ont la
/// priorité sur le fichier ; sans aucun, accès anonyme.
pub fn list_shares(
    lister: &dyn ShareLister,
    host: &str,
    username: &str,
    password: SecretString,
    credentials_file_content: Option<&str>,
) -> Result<Vec<String>, ListError> {
    let auth = resolve_auth(username, password, credentials_file_content);
    lister.list(host, auth.as_ref()).map(visible_shares)
}

/// Réponse brute exposée pour les doublures de test.
pub fn expose(password: &SecretString) -> &str {
    password.expose_secret()
}

#[cfg(test)]
#[allow(clippy::type_complexity)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        shares: Vec<String>,
        error: Option<ListError>,
        calls: Mutex<Vec<(String, Option<(String, String, String)>)>>,
    }

    impl ShareLister for Fake {
        fn list(&self, host: &str, auth: Option<&Auth>) -> Result<Vec<String>, ListError> {
            self.calls.lock().unwrap().push((
                host.to_owned(),
                auth.map(|a| {
                    (
                        a.username.clone(),
                        expose(&a.password).to_owned(),
                        a.workgroup.clone(),
                    )
                }),
            ));
            match &self.error {
                Some(e) => Err(e.clone()),
                None => Ok(self.shares.clone()),
            }
        }
    }

    fn pw(s: &str) -> SecretString {
        SecretString::from(s.to_owned())
    }

    fn calls(f: &Fake) -> Vec<(String, Option<(String, String, String)>)> {
        f.calls.lock().unwrap().clone()
    }

    #[test]
    fn hosts_are_sorted_by_name() {
        let host = |n: &str| SambaHost {
            name: n.into(),
            hostname: format!("{n}.local"),
            address: "192.0.2.1".into(),
        };
        let sorted = sort_hosts(vec![host("zeta"), host("Alpha")]);
        assert_eq!(sorted[0].name, "Alpha");
    }

    #[test]
    fn special_shares_are_hidden_and_the_rest_sorted() {
        let fake = Fake {
            shares: ["photos", "IPC$", "Music", "admin$", "photos"]
                .map(String::from)
                .to_vec(),
            ..Fake::default()
        };
        assert_eq!(
            list_shares(&fake, "192.0.2.10", "", pw(""), None).unwrap(),
            ["Music", "photos"]
        );
    }

    #[test]
    fn anonymous_without_credentials() {
        let fake = Fake::default();
        list_shares(&fake, "nas", "", pw(""), None).unwrap();
        assert_eq!(calls(&fake), vec![("nas".to_owned(), None)]);
    }

    #[test]
    fn credentials_file_is_used_and_typed_credentials_win() {
        let fake = Fake::default();
        let file = "username=alice\npassword=p=ss word\ndomain=HOME\n";
        list_shares(&fake, "nas", "", pw(""), Some(file)).unwrap();
        list_shares(&fake, "nas", "bob", pw("secret"), Some(file)).unwrap();
        list_shares(&fake, "nas", "OFFICE\\bob", pw("secret"), None).unwrap();
        let c = calls(&fake);
        assert_eq!(
            c[0].1,
            Some(("alice".into(), "p=ss word".into(), "HOME".into()))
        );
        assert_eq!(c[1].1, Some(("bob".into(), "secret".into(), String::new())));
        assert_eq!(
            c[2].1,
            Some(("bob".into(), "secret".into(), "OFFICE".into()))
        );
    }

    #[test]
    fn errors_are_propagated() {
        let fake = Fake {
            error: Some(ListError::AccessDenied),
            ..Fake::default()
        };
        assert_eq!(
            list_shares(&fake, "nas", "", pw(""), None),
            Err(ListError::AccessDenied)
        );
    }

    #[test]
    fn remote_addresses() {
        assert_eq!(
            split_remote_address("//192.0.2.10/photos"),
            ("192.0.2.10".into(), "photos".into())
        );
        assert_eq!(
            split_remote_address("//nas/share/sub"),
            ("nas".into(), "share/sub".into())
        );
        assert_eq!(split_remote_address("//nas"), ("nas".into(), String::new()));
        assert_eq!(
            split_remote_address("nas/share"),
            (String::new(), String::new())
        );
        assert_eq!(build_remote_address(" nas ", "/photos/"), "//nas/photos");
    }

    #[test]
    fn smbclient_output() {
        let out =
            "Disk|Public|Docs\nDisk|Música é|\nPrinter|lp|x\nIPC|IPC$|IPC Service\nDisk|admin$|\n";
        assert_eq!(
            visible_shares(parse_smbclient_listing(out)),
            ["Música é", "Public"]
        );
        assert_eq!(
            classify_smbclient_error("session setup failed: NT_STATUS_LOGON_FAILURE"),
            ListError::AccessDenied
        );
        assert_eq!(
            classify_smbclient_error("Connection to x failed (Error NT_STATUS_HOST_UNREACHABLE)"),
            ListError::Unreachable
        );
        assert!(matches!(
            classify_smbclient_error("weird"),
            ListError::Failed(_)
        ));
    }
}
