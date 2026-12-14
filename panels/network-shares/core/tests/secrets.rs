//! Secrets : le mot de passe (valeur témoin `SENTINEL`) n'est jamais écrit dans
//! un fichier, ni dans `settings.json`, le Nix généré, le plan, les `Debug`,
//! les événements ou les messages d'erreur ; il ne voyage que par le magasin
//! de secrets (entrée standard du helper), vers `smbpasswd -s` ou vers le
//! fichier d'identifiants `0600`, et vers `smbclient` par `PASSWD`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

mod common;

use std::sync::Arc;

use common::*;
use glfos_core::contract::ExecutionOutcome;
use glfos_core::entity::HelperExit;
use glfos_panel_api::{PanelBackend, PrivilegedHandler, SecretStore};
use glfos_panel_network_shares::credentials::domain::{
    CredentialsError, CredentialsRequest, CredentialsStore,
};
use glfos_panel_network_shares::credentials::infrastructure::HelperCredentialsStore;
use glfos_panel_network_shares::discovery::domain::{Auth, ListError};
use glfos_panel_network_shares::local::domain::{Access, LocalShare};
use glfos_panel_network_shares::privileged::NetworkSharesHandler;
use glfos_panel_network_shares::shared::{CredentialsContent, SambaUser};
use glfos_panel_network_shares::NetworkSharesBackend;
use glfos_panel_testkit::doubles::FakeExecutor;
use glfos_panel_testkit::{NixosTree, TestPorts};
use secrecy::{ExposeSecret, SecretString};

fn secret(text: &str) -> SecretString {
    SecretString::from(text.to_owned())
}

fn dedicated(account: &str) -> LocalShare {
    let mut s = LocalShare::new(
        "Docs",
        "/srv/docs",
        Access::Dedicated {
            account: SambaUser::new(account).unwrap(),
        },
    );
    s.force_user = "glfuser".into();
    s
}

fn assert_clean(what: &str, text: &str) {
    assert!(
        !text.contains(SENTINEL),
        "{what} contient le secret :\n{text}"
    );
}

#[test]
fn a_dedicated_account_password_only_travels_in_the_secret_store() {
    let base = NixosTree::fresh_install();
    let mut b = load(&base);
    b.features_mut()
        .local
        .add(dedicated("docshare"), Some(secret(SENTINEL)))
        .unwrap();

    // État du panneau.
    assert_clean("Debug du panneau", &format!("{b:?}"));
    assert_clean(
        "résumé des changements",
        &format!("{:?}", b.pending_summary()),
    );
    assert_clean("santé", &format!("{:?}", b.health()));
    assert_clean("Debug des fonctionnalités", &format!("{:?}", b.features()));

    let c = b.contribution().unwrap();
    // Contribution : fichiers, actions, Debug de l'ensemble.
    assert_clean("Debug de la contribution", &format!("{c:?}"));
    assert_clean("actions", &serde_json::to_string(&c.actions).unwrap());
    for op in &c.files {
        assert_clean("opération de fichier", &format!("{op:?}"));
    }
    // Le secret existe bien, une seule fois, sous un identifiant fixe.
    assert_eq!(c.secrets.len(), 1);
    assert_eq!(c.secrets[0].id().as_str(), "samba:docshare");
    assert_eq!(c.secrets[0].value().expose_secret(), SENTINEL);
    assert!(format!("{:?}", c.secrets[0]).contains("REDACTED"));

    // Arborescence écrite : aucun fichier ne contient le secret.
    let written = apply(&base, &b);
    for (path, content) in written.files() {
        assert_clean(path, &String::from_utf8_lossy(content));
    }
    assert!(written.get_str(JSON).unwrap().contains("docshare"));

    // L'action passe le handler et ne porte que l'identifiant du secret.
    let mut store = SecretStore::default();
    store.insert(c.secrets[0].clone());
    let action = NetworkSharesHandler.parse(&c.actions[0], &store).unwrap();
    assert_clean("description de l'action", &action.describe());
}

#[test]
fn discarding_or_reloading_forgets_the_passwords() {
    let base = NixosTree::fresh_install();
    let mut b = load(&base);
    b.features_mut()
        .local
        .add(dedicated("docshare"), Some(secret(SENTINEL)))
        .unwrap();
    b.discard();
    assert!(b.contribution().unwrap().secrets.is_empty());
    assert!(!b.has_pending_changes());
    // Après application et rechargement, rien n'est en attente.
    let mut b = load(&base);
    b.features_mut()
        .local
        .add(dedicated("docshare"), Some(secret(SENTINEL)))
        .unwrap();
    let applied = apply(&base, &b);
    let again = load(&applied);
    assert!(again.contribution().unwrap().secrets.is_empty());
}

#[test]
fn a_refused_password_is_not_echoed() {
    let mut b = load(&NixosTree::fresh_install());
    for bad in [
        format!("{SENTINEL}\nsecond"),
        format!("{SENTINEL}{}", "x".repeat(300)),
    ] {
        let err = b
            .features_mut()
            .local
            .add(dedicated("docshare"), Some(secret(&bad)))
            .unwrap_err();
        assert_clean("message d'erreur", &format!("{err:?} {err}"));
    }
}

#[test]
fn the_credentials_password_goes_through_the_helper_secret_store_only() {
    let t = TestPorts::new();
    let executor = Arc::clone(&t.executor);
    let store = HelperCredentialsStore::new(executor.clone(), false);
    let request = CredentialsRequest {
        name: "nas".into(),
        username: "alice".into(),
        domain: "HOME".into(),
        password: secret(SENTINEL),
    };
    assert_clean("Debug de la demande", &format!("{request:?}"));
    store.write(&request).unwrap();
    let calls = executor.calls().all();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_clean("requête du helper", &format!("{call:?}"));
    assert_clean("plan", &format!("{:?}", call.request));
    // Seul l'identifiant du secret est connu de la requête.
    assert_eq!(call.secret_ids.len(), 1);
    assert_eq!(call.secret_ids[0].as_str(), "credentials-password");
    assert!(!call.options.dry_run);
}

#[test]
fn credentials_errors_do_not_leak_the_password() {
    let request = || CredentialsRequest {
        name: "nas".into(),
        username: "alice".into(),
        domain: String::new(),
        password: secret(SENTINEL),
    };
    for executor in [
        FakeExecutor::cancelled(),
        FakeExecutor::exiting(HelperExit::Failed),
        FakeExecutor::scripted(vec![], Ok(ExecutionOutcome::Abnormal("crash".into()))),
    ] {
        let store = HelperCredentialsStore::new(Arc::new(executor), false);
        let err = store.write(&request()).unwrap_err();
        assert!(matches!(
            err,
            CredentialsError::Cancelled | CredentialsError::Failed(_)
        ));
        assert_clean("erreur", &format!("{err:?}"));
    }
    // Validation de la tâche du panneau : un mot de passe invalide n'est pas répété.
    let t = TestPorts::new();
    let b = NetworkSharesBackend::new(t.ports());
    let mut bad = request();
    bad.password = secret(&format!("{SENTINEL}\nx"));
    let err = b.write_credentials_job(bad)().unwrap_err();
    assert_clean("erreur de validation", &format!("{err:?}"));
    // Aucune requête n'est partie.
    assert!(t.executor.calls().is_empty());
}

#[test]
fn credentials_task_goes_through_the_helper_in_dry_run_too() {
    let t = TestPorts::new();
    let store = HelperCredentialsStore::new(t.executor.clone(), true);
    let request = CredentialsRequest {
        name: "nas".into(),
        username: "alice".into(),
        domain: String::new(),
        password: secret(SENTINEL),
    };
    store.write(&request).unwrap();
    assert!(t.executor.calls().all()[0].options.dry_run);
}

#[test]
fn debug_of_the_small_types_hides_the_password() {
    let auth = Auth {
        username: "alice".into(),
        password: secret(SENTINEL),
        workgroup: "HOME".into(),
    };
    assert_clean("Auth", &format!("{auth:?}"));
    let content = CredentialsContent::parse(&format!("username=alice\npassword={SENTINEL}\n"));
    assert_eq!(content.password, SENTINEL);
    assert_clean("CredentialsContent", &format!("{content:?}"));
    assert_clean("ListError", &format!("{:?}", ListError::Failed("x".into())));
}

#[test]
fn credentials_file_names_are_listed_but_never_read() {
    // Le panneau liste `/etc/samba/credentials` : il ne lit jamais leur contenu.
    let t = TestPorts::new();
    let dir = t
        .paths
        .resolve(std::path::Path::new("/etc/samba/credentials"));
    t.fs.insert(dir.join("nas"), format!("password={SENTINEL}\n"));
    let b = load_with(&t);
    assert_eq!(b.features().credentials.files(), ["nas"]);
    assert_clean("Debug du panneau", &format!("{b:?}"));
    assert_clean("santé", &format!("{:?}", b.health()));
    let read: Vec<String> =
        t.fs.paths_read()
            .iter()
            .map(|p| p.display().to_string())
            .collect();
    assert!(
        read.iter().all(|p| !p.ends_with("credentials/nas")),
        "{read:?}"
    );
}

#[test]
fn a_credentials_file_read_by_hand_is_not_kept_in_the_settings() {
    // Un chemin de fichier d'identifiants est une donnée ; son contenu non.
    let mut b = load(&NixosTree::fresh_install());
    let mut share = glfos_panel_network_shares::remote::domain::RemoteShare::new(
        "/media/nas",
        "NAS",
        "//nas/data",
    );
    share.credentials = "/etc/samba/credentials/nas".into();
    b.features_mut().remote.add(share).unwrap();
    let tree = apply(&NixosTree::fresh_install(), &b);
    let json = tree.get_str(JSON).unwrap();
    assert!(json.contains("/etc/samba/credentials/nas"));
    assert!(!json.to_lowercase().contains("password"));
}
