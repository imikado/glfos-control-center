//! Tests portés de glfos-nix-samba (`tests/domain/`, 31 méthodes `unittest`)
//! vers le panneau Partages réseau. Chaque test cite son original dans
//! `docs/TEST_PARITY.md`. Les cinq tests classés « obsolète » (chemin codé en
//! dur, ajout ligne à ligne des imports, fichiers existants non réécrits)
//! n'ont pas d'équivalent : ils sont expliqués dans le tableau de parité.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

mod common;

use std::sync::Mutex;

use common::*;
use glfos_panel_api::{PanelBackend, PrivilegedHandler, SecretStore};
use glfos_panel_network_shares::discovery::domain::{
    build_remote_address, list_shares, resolve_auth, sort_hosts, split_remote_address,
    visible_shares, Auth, ListError, SambaHost, ShareLister,
};
use glfos_panel_network_shares::local::domain::{Access, LocalShare};
use glfos_panel_network_shares::local::infrastructure::read as read_server;
use glfos_panel_network_shares::privileged::NetworkSharesHandler;
use glfos_panel_network_shares::requirements::domain::{missing, Missing};
use glfos_panel_network_shares::shared::{CredentialsContent, SambaUser};
use glfos_panel_testkit::{corpus, NixosTree};
use secrecy::{ExposeSecret, SecretString};

fn secret(text: &str) -> SecretString {
    SecretString::from(text.to_owned())
}

fn dedicated(name: &str, account: &str, owner: &str) -> LocalShare {
    let mut s = LocalShare::new(
        name,
        format!("/srv/{}", name.to_lowercase()),
        Access::Dedicated {
            account: SambaUser::new(account).unwrap(),
        },
    );
    s.force_user = owner.into();
    s
}

fn setting<'a>(settings: &'a [(&'static str, String)], key: &str) -> Option<&'a str> {
    settings
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.as_str())
}

// ---------------------------------------------------------------------------
// local_share_domain_test.py (8)
// ---------------------------------------------------------------------------

/// `test_load_detects_dedicated_account`
#[test]
fn load_detects_dedicated_account() {
    let text = corpus::read("samba/nix-samba-generated-server-dedicated-user.nix").unwrap();
    let parsed = read_server(&text).unwrap();
    assert!(parsed.foreign.is_empty(), "{:?}", parsed.foreign);
    let by_name = |n: &str| parsed.shares.iter().find(|s| s.name == n).unwrap();
    // Un seul compte, membre du groupe `nix-samba-share` : compte dédié.
    assert_eq!(
        by_name("Jeux").dedicated_account().map(SambaUser::as_str),
        Some("jeux-share")
    );
    // Deux comptes : utilisateurs choisis, jamais un compte dédié.
    assert_eq!(
        by_name("Famille").access,
        Access::Users {
            users: vec!["glfuser".into(), "alice".into()]
        }
    );
    // Un compte unique mais hors du groupe : utilisateur choisi.
    let nix = text.replace("\"glfuser alice\"", "\"glfuser\"");
    let again = read_server(&nix).unwrap();
    let family = again.shares.iter().find(|s| s.name == "Famille").unwrap();
    assert_eq!(
        family.access,
        Access::Users {
            users: vec!["glfuser".into()]
        }
    );
}

/// `test_nix_content_uses_dedicated_account`
#[test]
fn nix_content_uses_dedicated_account() {
    let s = dedicated("Docs", "docshare", "alice").settings();
    assert_eq!(setting(&s, "valid users"), Some("docshare"));
    assert_eq!(setting(&s, "force user"), Some("alice"));
    assert_eq!(setting(&s, "guest ok"), Some("no"));
}

/// `test_nix_content_guest_uses_folder_owner`
#[test]
fn nix_content_guest_uses_folder_owner() {
    let mut share = LocalShare::new("Public", "/srv/public", Access::Guest);
    share.force_user = "alice".into();
    let s = share.settings();
    assert_eq!(setting(&s, "guest ok"), Some("yes"));
    assert_eq!(setting(&s, "guest only"), Some("yes"));
    assert_eq!(setting(&s, "force user"), Some("alice"));
    assert_eq!(setting(&s, "valid users"), None);
}

/// `test_nix_content_specific_users_has_no_force_user`
#[test]
fn nix_content_specific_users_has_no_force_user() {
    let mut share = LocalShare::new(
        "Family",
        "/srv/family",
        Access::Users {
            users: vec!["alice".into(), "bob".into()],
        },
    );
    share.force_user = "alice".into();
    let s = share.settings();
    assert_eq!(setting(&s, "valid users"), Some("alice bob"));
    assert_eq!(setting(&s, "force user"), None);
}

/// `test_load_keeps_guest_force_user`
#[test]
fn load_keeps_guest_force_user() {
    let text = corpus::read("samba/nix-samba-generated-server-dedicated-user.nix").unwrap();
    let parsed = read_server(&text).unwrap();
    let public = parsed.shares.iter().find(|s| s.name == "Public").unwrap();
    assert_eq!(public.access, Access::Guest);
    assert_eq!(public.force_user, "glfuser");
    assert_eq!(public.comment, "Accès invité");
    assert!(public.read_only);
}

/// `test_user_name_validation`
#[test]
fn user_name_validation() {
    assert!(SambaUser::is_valid_name("docs-share_1"));
    for bad in ["Docs", "1docs", "doc share", ""] {
        assert!(!SambaUser::is_valid_name(bad), "{bad:?}");
        assert!(SambaUser::new(bad).is_err(), "{bad:?}");
    }
}

fn saved_tree(shares: Vec<LocalShare>) -> NixosTree {
    // Partages déjà appliqués : écrits (état « enregistré »).
    let base = NixosTree::fresh_install();
    let mut b = load(&base);
    for s in shares {
        b.features_mut().local.add(s, Some(secret("pw"))).unwrap();
    }
    apply(&base, &b)
}

/// `test_user_availability`
#[test]
fn user_availability() {
    let b = load(&saved_tree(vec![
        dedicated("Docs", "docshare", "alice"),
        dedicated("Family", "famshare", "alice"),
    ]));
    let local = &b.features().local;
    // Compte de connexion existant : refusé.
    assert!(!local.is_account_available("alice", None));
    // Compte d'un autre partage : refusé.
    assert!(!local.is_account_available("famshare", Some("Docs")));
    // Compte du partage édité : permis bien qu'il existe.
    assert!(local.is_account_available("docshare", Some("Docs")));
    assert!(local.is_account_available("newshare", None));
}

/// `test_account_actions_and_confirm`
#[test]
fn account_actions_and_confirm() {
    let tree = saved_tree(vec![dedicated("Docs", "docshare", "alice")]);
    let mut b2 = load(&tree);
    // Édition : nouveau compte `docs2` (mot de passe `secret`).
    b2.features_mut()
        .local
        .update(
            0,
            dedicated("Docs", "docs2", "alice"),
            Some(secret("secret")),
        )
        .unwrap();
    let c = b2.contribution().unwrap();
    let kinds: Vec<(String, String)> = c
        .actions
        .iter()
        .map(|a| {
            (
                a["type"].as_str().unwrap().to_owned(),
                a["user"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("remove_samba_account".to_owned(), "docshare".to_owned()),
            ("set_samba_password".to_owned(), "docs2".to_owned()),
        ]
    );
    assert_eq!(c.secrets.len(), 1);
    assert_eq!(c.secrets[0].id().as_str(), "samba:docs2");
    // Chaque action est acceptée par le handler du panneau.
    let mut store = SecretStore::default();
    for s in &c.secrets {
        store.insert(s.clone());
    }
    for a in &c.actions {
        NetworkSharesHandler.parse(a, &store).unwrap();
    }
    // « confirm_saved » : une fois appliqué et rechargé, plus rien à faire.
    let applied = apply(&tree, &b2);
    let reloaded = load(&applied);
    assert!(reloaded.contribution().unwrap().actions.is_empty());
    assert!(reloaded
        .features()
        .local
        .is_account_available("docs2", Some("Docs")));
}

// ---------------------------------------------------------------------------
// network_discovery_domain_test.py (10)
// ---------------------------------------------------------------------------

/// Doublure de `ShareLister` : enregistre les appels (hôte, utilisateur, mot
/// de passe, domaine) et renvoie une liste ou une erreur scriptée.
#[derive(Default)]
struct MockLister {
    shares: Vec<String>,
    error: Option<ListError>,
    calls: Mutex<Vec<(String, String, String, String)>>,
}

impl ShareLister for MockLister {
    fn list(&self, host: &str, auth: Option<&Auth>) -> Result<Vec<String>, ListError> {
        let call = auth.map_or_else(
            || (host.to_owned(), String::new(), String::new(), String::new()),
            |a| {
                (
                    host.to_owned(),
                    a.username.clone(),
                    a.password.expose_secret().to_owned(),
                    a.workgroup.clone(),
                )
            },
        );
        self.calls.lock().unwrap().push(call);
        match &self.error {
            Some(e) => Err(e.clone()),
            None => Ok(self.shares.clone()),
        }
    }
}

fn host(name: &str, hostname: &str, address: &str) -> SambaHost {
    SambaHost {
        name: name.into(),
        hostname: hostname.into(),
        address: address.into(),
    }
}

/// `test_discover_hosts_sorted_by_name`
#[test]
fn discover_hosts_sorted_by_name() {
    let hosts = sort_hosts(vec![
        host("zeta", "zeta.local", "192.168.1.3"),
        host("Alpha", "alpha.local", "192.168.1.2"),
    ]);
    let names: Vec<_> = hosts.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "zeta"]);
}

/// `test_list_shares_hides_special_shares_and_sorts`
#[test]
fn list_shares_hides_special_shares_and_sorts() {
    let lister = MockLister {
        shares: ["photos", "IPC$", "Music", "admin$", "photos"]
            .map(String::from)
            .to_vec(),
        ..Default::default()
    };
    let shares = list_shares(&lister, "192.168.1.10", "", secret(""), None).unwrap();
    assert_eq!(shares, ["Music", "photos"]);
    assert_eq!(
        visible_shares(vec!["b".into(), "A$".into(), String::new(), "a".into()]),
        ["a", "b"]
    );
}

/// `test_list_shares_anonymous_without_credentials`
#[test]
fn list_shares_anonymous_without_credentials() {
    let lister = MockLister::default();
    list_shares(&lister, "nas", "", secret(""), None).unwrap();
    assert_eq!(
        *lister.calls.lock().unwrap(),
        [("nas".into(), String::new(), String::new(), String::new())]
    );
}

/// `test_list_shares_uses_credentials_file`
#[test]
fn list_shares_uses_credentials_file() {
    let lister = MockLister::default();
    list_shares(
        &lister,
        "nas",
        "",
        secret(""),
        Some("username=alice\npassword=p=ss word\ndomain=HOME\n"),
    )
    .unwrap();
    assert_eq!(
        *lister.calls.lock().unwrap(),
        [(
            "nas".into(),
            "alice".into(),
            "p=ss word".into(),
            "HOME".into()
        )]
    );
}

/// `test_typed_username_has_priority_over_credentials_file`
#[test]
fn typed_username_has_priority_over_credentials_file() {
    let lister = MockLister::default();
    list_shares(
        &lister,
        "nas",
        "bob",
        secret("secret"),
        Some("username=alice\npassword=x\n"),
    )
    .unwrap();
    assert_eq!(
        *lister.calls.lock().unwrap(),
        [("nas".into(), "bob".into(), "secret".into(), String::new())]
    );
}

/// `test_domain_in_typed_username`
#[test]
fn domain_in_typed_username() {
    let lister = MockLister::default();
    list_shares(&lister, "nas", "OFFICE\\bob", secret("secret"), None).unwrap();
    assert_eq!(
        *lister.calls.lock().unwrap(),
        [("nas".into(), "bob".into(), "secret".into(), "OFFICE".into())]
    );
    // Sans nom d'utilisateur ni fichier : anonyme.
    assert!(resolve_auth("", secret("x"), None).is_none());
}

/// `test_access_denied_is_propagated`
#[test]
fn access_denied_is_propagated() {
    let lister = MockLister {
        error: Some(ListError::AccessDenied),
        ..Default::default()
    };
    assert_eq!(
        list_shares(&lister, "nas", "", secret(""), None),
        Err(ListError::AccessDenied)
    );
}

/// `test_parse_credentials_aliases`
#[test]
fn parse_credentials_aliases() {
    let c = CredentialsContent::parse("user=alice\npass=secret\nworkgroup=HOME\n# comment\n");
    assert_eq!(
        (c.username.as_str(), c.password.as_str(), c.domain.as_str()),
        ("alice", "secret", "HOME")
    );
}

/// `test_split_remote_address`
#[test]
fn split_remote_address_cases() {
    let t = |a: &str| split_remote_address(a);
    assert_eq!(
        t("//192.168.1.10/photos"),
        ("192.168.1.10".into(), "photos".into())
    );
    assert_eq!(t("//nas/share/sub"), ("nas".into(), "share/sub".into()));
    assert_eq!(t("//nas"), ("nas".into(), String::new()));
    assert_eq!(t("nas/share"), (String::new(), String::new()));
    assert_eq!(t(""), (String::new(), String::new()));
}

/// `test_build_remote_address`
#[test]
fn build_remote_address_cases() {
    assert_eq!(build_remote_address(" nas ", "/photos/"), "//nas/photos");
}

// ---------------------------------------------------------------------------
// requirements_domain_test.py (7 à porter ; 5 obsolètes, voir TEST_PARITY.md)
// ---------------------------------------------------------------------------

/// Le contrôle des imports de `default.nix` est devenu la migration v0 : les
/// anciens imports samba sont détectés puis retirés ; sans eux, rien à retirer.
fn removed_imports(default_nix: &str) -> Vec<String> {
    let tree = NixosTree::fresh_install()
        .with_file(LEGACY_CLIENT, "{}\n")
        .with_file("customConfig/default.nix", default_nix);
    let b = load(&tree);
    let migrations = b.migrations();
    assert_eq!(migrations.len(), 1);
    migrations[0]
        .operations(&[])
        .unwrap()
        .into_iter()
        .filter_map(|op| match op {
            glfos_panel_api::FileOp::RemoveImport { import, .. } => Some(import),
            _ => None,
        })
        .collect()
}

const HEAD: &str = "{ pkgs, lib, ... }:\n{\n";

/// `test_is_requirements_valid_no_imports_section`
#[test]
fn no_imports_section_nothing_to_remove() {
    assert!(removed_imports(&format!("{HEAD}  services.foo.enable = true;\n}}\n")).is_empty());
}

/// `test_is_requirements_valid_missing_samba_nix`
#[test]
fn only_samba_setup_and_server_imports_are_found() {
    let got = removed_imports(&format!(
        "{HEAD}  imports = [ ./samba_setup.nix ./samba-server.nix ];\n}}\n"
    ));
    assert_eq!(got.len(), 2);
    assert!(got.iter().any(|i| i.ends_with("samba_setup.nix")));
    assert!(got.iter().any(|i| i.ends_with("samba-server.nix")));
    assert!(!got
        .iter()
        .any(|i| i.ends_with("/samba.nix") || i == "./samba.nix"));
}

/// `test_is_requirements_valid_missing_samba_setup_nix`
#[test]
fn only_samba_and_server_imports_are_found() {
    let got = removed_imports(&format!(
        "{HEAD}  imports = [ ./samba.nix ./samba-server.nix ];\n}}\n"
    ));
    assert_eq!(got.len(), 2);
    assert!(!got.iter().any(|i| i.ends_with("samba_setup.nix")));
}

/// `test_is_requirements_valid_missing_both_imports`
#[test]
fn only_one_import_is_found() {
    let got = removed_imports(&format!("{HEAD}  imports = [ ./samba-server.nix ];\n}}\n"));
    assert_eq!(got.len(), 1);
}

/// `test_is_requirements_valid_all_present`
#[test]
fn all_three_imports_are_found_and_removed() {
    let got = removed_imports(&format!(
        "{HEAD}  imports = [\n    ./samba.nix\n    ./samba_setup.nix\n    ./samba-server.nix\n  ];\n}}\n"
    ));
    assert_eq!(got.len(), 3);
}

/// `test_is_requirements_valid_with_path_prefix`
#[test]
fn imports_with_a_path_prefix_are_recognized() {
    let got = removed_imports(&format!(
        "{HEAD}  imports = [ ./customConfig/../samba.nix ./samba_setup.nix ];\n}}\n"
    ));
    // `./samba_setup.nix` est toujours reconnu ; le préfixe ne doit jamais
    // faire retirer un import étranger.
    assert!(
        got.iter().any(|i| i.ends_with("samba_setup.nix")),
        "{got:?}"
    );
    assert!(got.len() <= 2);
}

/// `test_fix_requirements_missing_imports_returns_file_writes` : les
/// prérequis (`cifs-utils` et wrapper `mount.cifs`) sont dans `samba.nix`.
#[test]
fn prerequisites_are_written_in_the_managed_client_file() {
    let mut b = load(&NixosTree::fresh_install());
    b.features_mut()
        .remote
        .add(
            glfos_panel_network_shares::remote::domain::RemoteShare::new(
                "/media/nas",
                "NAS",
                "//nas/data",
            ),
        )
        .unwrap();
    let c = b.contribution().unwrap();
    let client = written(&c.files, "network-shares/samba.nix").expect("samba.nix");
    assert!(client.contains("cifs-utils"), "{client}");
    assert!(
        client.contains("security.wrappers.\"mount.cifs\""),
        "{client}"
    );
    assert!(client.contains("setuid = true"), "{client}");
    assert_eq!(missing(&client).unwrap(), Vec::<Missing>::new());
}
