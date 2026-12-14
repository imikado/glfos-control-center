//! Snapshots `insta` du Nix généré et de `settings.json` sur un jeu d'entrées
//! représentatif, avec contrôle de syntaxe (`NixDocument`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

mod common;

use common::*;
use glfos_nix::NixDocument;
use glfos_panel_network_shares::local::domain::{Access, LocalShare};
use glfos_panel_network_shares::remote::domain::{MountBehavior, RemoteShare};
use glfos_panel_network_shares::shared::SambaUser;
use glfos_panel_testkit::insta::assert_snapshot;
use glfos_panel_testkit::NixosTree;
use secrecy::SecretString;

fn remotes() -> Vec<RemoteShare> {
    let mut photos = RemoteShare::new("/media/nas-photos", "Photos du NAS", "//nas.example/photos");
    photos.credentials = "/etc/samba/credentials/nas".into();
    photos.uid = Some(1000);
    photos.gid = Some(100);
    photos.behavior = MountBehavior::OnAccess;
    photos.idle_timeout = "60".into();
    photos.device_timeout = "5s".into();
    photos.mount_timeout = "5s".into();
    let mut public = RemoteShare::new(
        "/media/partage public",
        "Public",
        "//192.0.2.10/Public Docs",
    );
    public.behavior = MountBehavior::Boot;
    public.show_on_desktop = true;
    public.extra_options = vec!["guest".into(), "vers=3.0".into()];
    public.idle_timeout = String::new();
    public.device_timeout = String::new();
    public.mount_timeout = String::new();
    let special = RemoteShare::new(
        "/media/a\"b",
        "Libellé \"cité\"",
        "//nas.example/${x}\\share",
    );
    vec![photos, public, special]
}

fn locals() -> Vec<LocalShare> {
    let mut public = LocalShare::new("Public", "/srv/public", Access::Guest);
    public.comment = "Accès invité".into();
    public.force_user = "glfuser".into();
    let mut family = LocalShare::new(
        "Famille",
        "/home/glfuser/Partage",
        Access::Users {
            users: vec!["glfuser".into(), "alice".into()],
        },
    );
    family.read_only = false;
    let mut games = LocalShare::new(
        "Jeux",
        "/srv/jeux",
        Access::Dedicated {
            account: SambaUser::new("jeux-share").unwrap(),
        },
    );
    games.read_only = false;
    games.force_user = "glfuser".into();
    vec![public, family, games]
}

fn generated(remote: Vec<RemoteShare>, local: Vec<LocalShare>) -> NixosTree {
    let base = NixosTree::fresh_install();
    let mut b = load(&base);
    for s in remote {
        b.features_mut().remote.add(s).unwrap();
    }
    for s in local {
        let pw = s
            .dedicated_account()
            .map(|_| SecretString::from("pw-de-test".to_owned()));
        b.features_mut().local.add(s, pw).unwrap();
    }
    apply(&base, &b)
}

fn valid(tree: &NixosTree, rel: &str) -> String {
    let text = tree.get_str(rel).unwrap();
    NixDocument::parse(&text).unwrap_or_else(|e| panic!("{rel}: {e}\n{text}"));
    text
}

#[test]
fn client_with_three_shares() {
    let tree = generated(remotes(), vec![]);
    assert_snapshot!("client_three_shares", valid(&tree, NIX));
}

#[test]
fn client_prerequisites_only() {
    // Un seul partage minimal : les prérequis sont ajoutés autour.
    let tree = generated(vec![RemoteShare::new("/media/a", "a", "//h/s")], vec![]);
    assert_snapshot!("client_minimal", valid(&tree, NIX));
}

#[test]
fn server_with_three_kinds_of_access() {
    let tree = generated(vec![], locals());
    assert_snapshot!("server_three_access", valid(&tree, SERVER));
}

#[test]
fn server_without_a_dedicated_account_has_no_pending_service() {
    let tree = generated(vec![], locals()[..2].to_vec());
    assert_snapshot!("server_no_dedicated", valid(&tree, SERVER));
}

#[test]
fn settings_json_of_a_full_configuration() {
    let tree = generated(remotes(), locals());
    let json = tree.get_str(JSON).unwrap();
    assert!(!json.contains("pw-de-test"));
    assert_snapshot!("settings_full", json);
    // Même contenu qu'au chargement suivant : octet pour octet.
    let again = apply(&tree, &load(&tree));
    assert_eq!(again, tree);
}
