//! Actions root du panneau (`set_samba_password`, `remove_samba_account`,
//! `write_credentials_file`) : refus des entrées hostiles par le
//! `PrivilegedHandler`, effets exacts sur un système simulé (dossier
//! temporaire, programmes enregistrés et jamais lancés), droits des fichiers
//! créés (dossier `0755`, fichiers `0600`, spec §6.3).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

mod common;

use common::*;
use glfos_panel_api::{
    Phase, PrivilegedAction, PrivilegedHandler, Secret, SecretId, SecretStore, VecEventSink,
};
use glfos_panel_network_shares::privileged::{NetworkSharesHandler, SambaAction, SMBPASSWD};
use glfos_panel_network_shares::shared::{SambaUser, CREDENTIALS_DIR, PENDING_PASSWORDS_DIR};
use secrecy::SecretString;
use serde_json::{json, Value};

fn store(entries: &[(&str, &str)]) -> SecretStore {
    let mut s = SecretStore::default();
    for (id, value) in entries {
        s.insert(Secret::new(
            SecretId::new(*id).unwrap(),
            SecretString::from((*value).to_owned()),
        ));
    }
    s
}

fn parse(action: &Value, secrets: &SecretStore) -> Result<Box<dyn PrivilegedAction>, String> {
    NetworkSharesHandler
        .parse(action, secrets)
        .map_err(|r| r.reason)
}

fn set_password(user: &str) -> Value {
    json!({"type": "set_samba_password", "user": user, "secret": format!("samba:{user}")})
}

fn credentials(name: &str, username: &str, domain: &str) -> Value {
    json!({"type": "write_credentials_file", "name": name, "username": username,
           "domain": domain, "secret": "credentials-password"})
}

#[test]
fn the_handler_serves_the_panel_and_phases_are_right() {
    assert_eq!(NetworkSharesHandler.panel_id(), "network-shares");
    let s = store(&[("samba:docs", "pw"), ("credentials-password", "pw")]);
    assert_eq!(
        parse(&set_password("docs"), &s).unwrap().phase(),
        Phase::AfterRebuild
    );
    assert_eq!(
        parse(&json!({"type": "remove_samba_account", "user": "docs"}), &s)
            .unwrap()
            .phase(),
        Phase::AfterRebuild
    );
    assert_eq!(
        parse(&credentials("nas", "alice", ""), &s).unwrap().phase(),
        Phase::Immediate
    );
}

// ---------------------------------------------------------------------------
// Refus des entrées hostiles
// ---------------------------------------------------------------------------

#[test]
fn hostile_account_names_are_refused() {
    let s = store(&[("samba:x", "pw")]);
    for bad in [
        "",
        "Root",
        "-a",
        "a b",
        "a;b",
        "a\nb",
        "a/b",
        "../x",
        "$(id)",
        "a`id`",
        "é",
        "a\0b",
        "a:b",
        &"a".repeat(33),
    ] {
        for kind in ["set_samba_password", "remove_samba_account"] {
            let action = if kind == "set_samba_password" {
                json!({"type": kind, "user": bad, "secret": "samba:x"})
            } else {
                json!({"type": kind, "user": bad})
            };
            assert!(parse(&action, &s).is_err(), "{kind} {bad:?}");
        }
    }
}

#[test]
fn hostile_credentials_file_names_are_refused() {
    let s = store(&[("credentials-password", "pw")]);
    for bad in [
        "",
        ".",
        "..",
        "../x",
        "a/b",
        "/etc/passwd",
        "/etc/nixos/smb",
        ".hidden",
        "-rf",
        "a b",
        "a\nb",
        "a\0b",
        "é",
        "a;b",
        &"a".repeat(101),
    ] {
        assert!(
            parse(&credentials(bad, "alice", ""), &s).is_err(),
            "{bad:?}"
        );
    }
    for good in ["nas", "smb-credentials", "a.b_c", "_x", "9nas"] {
        assert!(parse(&credentials(good, "alice", ""), &s).is_ok(), "{good}");
    }
}

#[test]
fn hostile_credentials_content_is_refused() {
    let s = store(&[("credentials-password", "pw")]);
    for (user, domain) in [
        ("", ""),
        ("alice\npassword=evil", ""),
        ("alice", "HOME\nusername=root"),
        ("al\rice", ""),
        ("alice", "a\0b"),
    ] {
        assert!(
            parse(&credentials("nas", user, domain), &s).is_err(),
            "{user:?} {domain:?}"
        );
    }
}

#[test]
fn hostile_passwords_are_refused_and_never_echoed() {
    for bad in ["", "a\nb", "pw\r", "line1\nusername=root"] {
        let s = store(&[("samba:docs", bad), ("credentials-password", bad)]);
        for action in [set_password("docs"), credentials("nas", "alice", "")] {
            let err = parse(&action, &s).err().unwrap_or_else(|| {
                panic!("mot de passe {bad:?} accepté pour {action}");
            });
            assert!(!err.contains("username=root"), "{err}");
        }
    }
}

#[test]
fn missing_secret_is_refused() {
    let none = store(&[]);
    assert!(parse(&set_password("docs"), &none).is_err());
    assert!(parse(&credentials("nas", "alice", ""), &none).is_err());
    // Un secret d'un autre compte ne sert pas.
    let other = store(&[("samba:other", "pw")]);
    assert!(parse(&set_password("docs"), &other).is_err());
}

#[test]
fn unknown_or_malformed_actions_are_refused() {
    let s = store(&[("samba:docs", "pw"), ("credentials-password", "pw")]);
    for action in [
        json!({}),
        json!(null),
        json!("set_samba_password"),
        json!({"type": "run_shell", "command": "id"}),
        json!({"type": "remove_samba_account"}),
        json!({"type": "remove_samba_account", "user": "docs", "extra": 1}),
        json!({"type": "set_samba_password", "user": "docs", "secret": "samba:docs", "path": "/etc/passwd"}),
        json!({"type": "write_credentials_file", "name": "nas", "username": "a", "domain": "",
               "secret": "credentials-password", "dir": "/etc/nixos"}),
        json!({"type": "set_samba_password", "user": 1, "secret": "samba:docs"}),
        json!({"type": "set_samba_password", "user": "docs", "secret": "../x"}),
    ] {
        assert!(parse(&action, &s).is_err(), "{action}");
    }
}

/// Comptes visés par les actions : refus à l'exécution des comptes système et de
/// connexion, acceptation des comptes dédiés (BUG-TEST-12-001, corrigé).
const PASSWD: &str = "root:x:0:0::/root:/bin/sh\nnobody:x:65534:65534::/var/empty:/bin/nologin\ndaemon:x:2:2::/:/bin/nologin\nalice:x:1001:100::/home/alice:/bin/bash\njeux-share:x:990:990::/:/bin/nologin\n";
const GROUP: &str = "root:x:0:\nnix-samba-share:x:990:jeux-share\n";

fn try_run(action: &Value, user_secret: &str) -> Result<DirRoot, String> {
    let root = DirRoot::new();
    root.write_file_for_test("/etc/passwd", PASSWD);
    root.write_file_for_test("/etc/group", GROUP);
    let s = store(&[(user_secret, "pw")]);
    let action = parse(action, &s)?;
    action
        .run(&root, &mut VecEventSink::default())
        .map_err(|e| e.to_string())?;
    Ok(root)
}

#[test]
fn system_and_login_accounts_are_refused_at_run_time() {
    for user in ["root", "nobody", "daemon", "alice"] {
        let set = try_run(&set_password(user), &format!("samba:{user}"));
        assert!(set.is_err(), "set {user}");
        let rm = try_run(&json!({"type": "remove_samba_account", "user": user}), "x");
        assert!(rm.is_err(), "remove {user}");
    }
}

#[test]
fn dedicated_accounts_are_accepted() {
    let root = try_run(&set_password("jeux-share"), "samba:jeux-share").unwrap();
    assert_eq!(root.calls.borrow()[0].args, ["-s", "-a", "jeux-share"]);
    // Compte dédié qui n'existe pas encore : mot de passe en attente.
    assert!(try_run(&set_password("docs"), "samba:docs").is_ok());
    assert!(try_run(
        &json!({"type": "remove_samba_account", "user": "jeux-share"}),
        "x"
    )
    .is_ok());
}

/// Parité nix-samba : pour « utilisateurs choisis », l'ancienne application ne
/// posait AUCUN mot de passe Samba (elle affichait seulement « smbpasswd -a »).
/// Le panneau n'émet donc aucune action de mot de passe pour ces comptes, et le
/// helper refuse un compte de connexion : aucune régression.
#[test]
fn chosen_users_get_no_password_action_as_in_nix_samba() {
    use glfos_panel_api::PanelBackend;
    use glfos_panel_network_shares::local::domain::{Access, LocalShare};
    let base = glfos_panel_testkit::NixosTree::fresh_install();
    let mut b = load(&base);
    let users = Access::Users {
        users: vec!["glfuser".into(), "alice".into()],
    };
    b.features_mut()
        .local
        .add(LocalShare::new("Famille", "/srv/f", users), None)
        .unwrap();
    let c = b.contribution().unwrap();
    assert!(
        c.actions.is_empty() && c.secrets.is_empty(),
        "{:?}",
        c.actions
    );
}

// ---------------------------------------------------------------------------
// Effets, droits des fichiers, absence de secret en argument
// ---------------------------------------------------------------------------

fn run(action: &Value, secrets: &SecretStore, root: &DirRoot) -> VecEventSink {
    let action = parse(action, secrets).unwrap();
    let mut sink = VecEventSink::default();
    action.run(root, &mut sink).unwrap();
    sink
}

#[test]
fn credentials_file_is_0600_in_a_0755_directory() {
    let root = DirRoot::new();
    let s = store(&[("credentials-password", SENTINEL)]);
    run(&credentials("nas", "alice", "HOME"), &s, &root);
    assert_eq!(root.mode(CREDENTIALS_DIR), 0o755);
    let path = format!("{CREDENTIALS_DIR}/nas");
    assert_eq!(root.mode(&path), 0o600);
    assert_eq!(
        root.read(&path).unwrap(),
        format!("username=alice\ndomain=HOME\npassword={SENTINEL}\n")
    );
    // Une seule création, jamais sous /etc/nixos ni ailleurs.
    let files = root.all_files();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].0.ends_with("etc/samba/credentials/nas"));
    // Sans domaine, pas de ligne `domain=`.
    run(&credentials("other", "bob", ""), &s, &root);
    assert!(!root
        .read(&format!("{CREDENTIALS_DIR}/other"))
        .unwrap()
        .contains("domain="));
    // Idempotence : recréer remplace, sans doublon.
    run(&credentials("nas", "alice", "HOME"), &s, &root);
    assert_eq!(root.read(&path).unwrap().matches("password=").count(), 1);
    // Aucun programme lancé pour écrire un fichier d'identifiants.
    assert!(root.calls.borrow().is_empty());
}

#[test]
fn set_password_gives_it_on_stdin_only() {
    let root = DirRoot::new();
    // Le compte existe : /etc/passwd le déclare.
    root.write_file_for_test(
        "/etc/passwd",
        "root:x:0:0::/root:/bin/sh\ndocs:x:990:990::/:/bin/nologin\n",
    );
    root.write_file_for_test("/etc/group", "nix-samba-share:x:990:docs\n");
    let s = store(&[("samba:docs", SENTINEL)]);
    let sink = run(&set_password("docs"), &s, &root);
    let calls = root.calls.borrow();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call.program, std::path::Path::new(SMBPASSWD));
    assert_eq!(call.args, ["-s", "-a", "docs"]);
    // smbpasswd -s lit le mot de passe deux fois sur son entrée standard.
    assert_eq!(
        call.stdin.as_deref(),
        Some(format!("{SENTINEL}\n{SENTINEL}\n").as_bytes())
    );
    assert!(!call.args.iter().any(|a| a.contains(SENTINEL)));
    assert!(!call.program.to_string_lossy().contains(SENTINEL));
    // Rien n'est écrit en clair ; pas dans le journal non plus.
    assert!(root.all_files().iter().all(|(_, c)| !c.contains(SENTINEL)));
    assert!(!format!("{sink:?}").contains(SENTINEL));
}

#[test]
fn smbpasswd_is_an_absolute_store_path_not_looked_up_in_path() {
    assert!(SMBPASSWD.starts_with('/'), "{SMBPASSWD}");
    assert!(SMBPASSWD.ends_with("/smbpasswd"));
}

#[test]
fn set_password_failure_does_not_leak_the_password() {
    let mut root = DirRoot::new();
    root.status = 1;
    root.write_file_for_test("/etc/passwd", "docs:x:990:990::/:/bin/nologin\n");
    root.write_file_for_test("/etc/group", "nix-samba-share:x:990:docs\n");
    let s = store(&[("samba:docs", SENTINEL)]);
    let action = parse(&set_password("docs"), &s).unwrap();
    let mut sink = VecEventSink::default();
    let err = action.run(&root, &mut sink).unwrap_err();
    assert!(!err.to_string().contains(SENTINEL), "{err}");
    assert!(!format!("{sink:?}").contains(SENTINEL));
    assert!(root.all_files().iter().all(|(_, c)| !c.contains(SENTINEL)));
}

#[test]
fn an_account_not_yet_created_gets_a_pending_password() {
    let root = DirRoot::new();
    let s = store(&[("samba:docs", "pw-attente")]);
    run(&set_password("docs"), &s, &root);
    // Aucun appel à smbpasswd tant que le compte Unix n'existe pas.
    assert!(root.calls.borrow().is_empty());
    let pending = format!("{PENDING_PASSWORDS_DIR}/docs");
    assert_eq!(root.mode(PENDING_PASSWORDS_DIR), 0o700);
    assert_eq!(root.mode(&pending), 0o600);
    assert_eq!(root.read(&pending).unwrap(), "pw-attente\npw-attente\n");
}

#[test]
fn a_pending_password_is_removed_once_applied() {
    let root = DirRoot::new();
    let s = store(&[("samba:docs", "pw")]);
    run(&set_password("docs"), &s, &root); // en attente
    root.write_file_for_test("/etc/passwd", "docs:x:990:990::/:/bin/nologin\n");
    root.write_file_for_test("/etc/group", "nix-samba-share:x:990:docs\n");
    run(&set_password("docs"), &s, &root); // le compte existe maintenant
    assert!(root
        .read(&format!("{PENDING_PASSWORDS_DIR}/docs"))
        .is_none());
    assert_eq!(root.calls.borrow().len(), 1);
}

#[test]
fn remove_account_is_idempotent_and_clears_the_pending_file() {
    let root = DirRoot::new();
    let s = store(&[("samba:docs", "pw")]);
    run(&set_password("docs"), &s, &root); // crée un fichier en attente
    let remove = json!({"type": "remove_samba_account", "user": "docs"});
    run(&remove, &s, &root);
    run(&remove, &s, &root); // deuxième fois : aucune erreur
    assert!(root
        .read(&format!("{PENDING_PASSWORDS_DIR}/docs"))
        .is_none());
    let calls = root.calls.borrow();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].program.ends_with("pdbedit"));
    assert_eq!(calls[0].args, ["-x", "-u", "docs"]);
    assert_eq!(calls[0].stdin, None);
    assert_eq!(
        calls[0].program.parent(),
        std::path::Path::new(SMBPASSWD).parent()
    );
}

#[test]
fn removing_an_unknown_entry_is_not_an_error() {
    let mut root = DirRoot::new();
    root.status = 1; // pdbedit : entrée absente
    let s = store(&[]);
    let action = parse(
        &json!({"type": "remove_samba_account", "user": "ghost"}),
        &s,
    )
    .unwrap();
    action.run(&root, &mut VecEventSink::default()).unwrap();
}

#[test]
fn actions_serialize_to_the_documented_shape() {
    let user = SambaUser::new("docs").unwrap();
    let id = SambaAction::password_secret_id(&user).unwrap();
    assert_eq!(id.as_str(), "samba:docs");
    let v = SambaAction::SetSambaPassword {
        user: user.clone(),
        secret: id,
    }
    .to_value();
    assert_eq!(
        v,
        json!({"type": "set_samba_password", "user": "docs", "secret": "samba:docs"})
    );
    assert_eq!(
        SambaAction::RemoveSambaAccount { user }.to_value(),
        json!({"type": "remove_samba_account", "user": "docs"})
    );
    assert_eq!(
        SambaAction::credentials_secret_id().as_str(),
        "credentials-password"
    );
}
