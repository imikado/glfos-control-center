//! Validation des formulaires du panneau (adresses, points de montage, délais,
//! UID/GID, noms de partages et de comptes, fichiers d'identifiants) et
//! actions côté utilisateur (signets GTK/KDE, raccourci bureau).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

mod common;

use common::*;
use glfos_core::contract::{Desktop, PortError};
use glfos_panel_api::PanelBackend;
use glfos_panel_network_shares::bookmarks::domain::{plan, uri_of, Entry, UserOp};
use glfos_panel_network_shares::bookmarks::infrastructure::apply as apply_user_ops;
use glfos_panel_network_shares::credentials::domain::{name_problem, CredentialsRequest};
use glfos_panel_network_shares::local::domain::{
    problems as local_problems, validate_against as local_validate, Access, LocalShare,
};
use glfos_panel_network_shares::remote::domain::{
    problems, validate_against, MountBehavior, RemoteShare,
};
use glfos_panel_network_shares::shared::{credentials_path_problem, SambaUser};
use glfos_panel_testkit::doubles::{DesktopCall, FakeDesktop};
use glfos_panel_testkit::{NixosTree, TestPorts};
use secrecy::SecretString;

fn share(mount: &str, address: &str) -> RemoteShare {
    RemoteShare::new(mount, "NAS", address)
}

// ----------------------------- adresses //hôte/partage ----------------------

#[test]
fn remote_addresses() {
    for ok in [
        "//nas/data",
        "//192.0.2.10/Public Docs",
        "//nas.example.org/a/b",
        "//[fe80::1]/x",
        "//nas/données é",
    ] {
        assert!(problems(&share("/media/x", ok)).is_empty(), "{ok}");
    }
    for bad in [
        "",
        "nas/data",
        "/nas/data",
        "//",
        "//nas",
        "//nas/",
        "///data",
        "smb://nas/data",
        "\\\\nas\\data",
        "//nas/da\nta",
        "//nas/data\0",
    ] {
        assert!(!problems(&share("/media/x", bad)).is_empty(), "{bad:?}");
    }
}

#[test]
fn mount_points() {
    for ok in ["/media/nas", "/mnt/a b", "/media/é", "/a"] {
        assert!(problems(&share(ok, "//h/s")).is_empty(), "{ok}");
    }
    for bad in [
        "",
        "media/nas",
        "./x",
        "/",
        "/media/../etc",
        "/a\nb",
        "~/x",
        "  ",
    ] {
        assert!(!problems(&share(bad, "//h/s")).is_empty(), "{bad:?}");
    }
}

#[test]
fn timeouts_accept_seconds_minutes_and_hours() {
    let with = |idle: &str| {
        let mut s = share("/media/x", "//h/s");
        s.idle_timeout = idle.into();
        s.device_timeout = idle.into();
        s.mount_timeout = idle.into();
        s
    };
    for ok in ["", "0", "300", "10s", "5m", "2h", "007"] {
        assert!(problems(&with(ok)).is_empty(), "{ok:?}");
    }
    for bad in [
        "s", "m", "-1", "1.5", "1x", "10 s", "1d", "1ms", "١٠", "+5", "5mm", "5\n",
    ] {
        assert!(!problems(&with(bad)).is_empty(), "{bad:?}");
    }
}

#[test]
fn uid_and_gid_are_numbers_or_kept_as_free_options() {
    // Champs numériques : un texte ne peut pas être saisi.
    let json = serde_json::json!({"mount_path":"/m","label":"m","address":"//h/s","uid":"root"});
    assert!(serde_json::from_value::<RemoteShare>(json).is_err());
    let json = serde_json::json!({"mount_path":"/m","label":"m","address":"//h/s","gid":-1});
    assert!(serde_json::from_value::<RemoteShare>(json).is_err());
    let json =
        serde_json::json!({"mount_path":"/m","label":"m","address":"//h/s","uid":4294967296u64});
    assert!(serde_json::from_value::<RemoteShare>(json).is_err());
    // Relus depuis un .nix : `uid=abc` reste une option libre, jamais perdue.
    let opts: Vec<String> = ["uid=1000", "gid=abc", "uid=-5"].map(String::from).to_vec();
    let s = share("/m", "//h/s").with_options(&opts);
    assert_eq!(s.uid, Some(1000));
    assert_eq!(s.gid, None);
    assert!(s.extra_options.contains(&"gid=abc".to_owned()));
    assert!(s.extra_options.contains(&"uid=-5".to_owned()));
    let written = s.options();
    assert!(written.contains(&"gid=abc".to_owned()));
    // Valeurs extrêmes valides.
    for id in [0u32, 1000, u32::MAX] {
        let mut s = share("/m", "//h/s");
        s.uid = Some(id);
        assert_eq!(
            share("/m", "//h/s").with_options(&s.options()).uid,
            Some(id)
        );
    }
}

#[test]
fn labels_and_behaviors() {
    let mut s = share("/media/x", "//h/s");
    s.label = String::new();
    assert!(!problems(&s).is_empty());
    s.label = "Mon\nNAS".into();
    assert!(!problems(&s).is_empty());
    s.label = "Mon NAS é".into();
    assert!(problems(&s).is_empty());
    // « À l'accès » : noauto ; « au démarrage » : pas de noauto.
    s.behavior = MountBehavior::OnAccess;
    assert!(s.options().contains(&"noauto".to_owned()));
    s.behavior = MountBehavior::Boot;
    assert!(!s.options().contains(&"noauto".to_owned()));
}

#[test]
fn credentials_paths() {
    for ok in [
        "",
        "/etc/samba/credentials/nas",
        "/home/alice/.smb",
        "/etc/nixos-backup/x",
    ] {
        assert_eq!(credentials_path_problem(ok), None, "{ok}");
    }
    for bad in [
        "smb",
        "/etc/nixos/smb-credentials",
        "/etc/nixos/",
        "/etc/nixos/sub/dir/file",
        "/nix/store/abc-creds",
        "/etc/samba/../nixos/x",
        "/a,uid=0",
        "/a\nb",
    ] {
        assert!(credentials_path_problem(bad).is_some(), "{bad:?}");
    }
    let mut s = share("/m", "//h/s");
    s.credentials = "/etc/nixos/x".into();
    assert!(!problems(&s).is_empty());
}

#[test]
fn mount_paths_are_unique() {
    let a = share("/media/a", "//h/a");
    assert!(validate_against(&share("/media/a", "//h/b"), std::slice::from_ref(&a)).is_err());
    assert!(validate_against(&share("/media/b", "//h/b"), &[a]).is_ok());
}

// ----------------------------- partages locaux -------------------------------

#[test]
fn local_share_names_and_folders() {
    let g = |n: &str, p: &str| local_problems(&LocalShare::new(n, p, Access::Guest));
    for ok in ["Public", "Mes docs", "a-b_c.d", "Docs2"] {
        assert!(g(ok, "/srv/x").is_empty(), "{ok}");
    }
    for bad in [
        "", "a/b", "a;b", "é", "GLOBAL", "Homes", "printers", "print$", " x", "x ", "a\nb", "a]b",
        "a[b", "a=b",
    ] {
        assert!(!g(bad, "/srv/x").is_empty(), "{bad:?}");
    }
    for bad in ["", "srv", "./srv", "/srv/\nx"] {
        assert!(!g("ok", bad).is_empty(), "{bad:?}");
    }
}

#[test]
fn local_users_and_owner() {
    let users = |u: &[&str]| {
        local_problems(&LocalShare::new(
            "ok",
            "/srv",
            Access::Users {
                users: u.iter().map(|s| (*s).to_owned()).collect(),
            },
        ))
    };
    assert!(users(&["alice", "bob"]).is_empty());
    assert!(!users(&[]).is_empty());
    assert!(!users(&["a b"]).is_empty());
    assert!(!users(&[""]).is_empty());
    let mut s = LocalShare::new("ok", "/srv", Access::Guest);
    s.force_user = "a b".into();
    assert!(!local_problems(&s).is_empty());
    s.force_user = "alice".into();
    s.comment = "x\ny".into();
    assert!(!local_problems(&s).is_empty());
}

#[test]
fn local_names_are_unique_without_regard_to_case() {
    let a = LocalShare::new("Docs", "/srv/a", Access::Guest);
    assert!(local_validate(
        &LocalShare::new("docs", "/srv/b", Access::Guest),
        std::slice::from_ref(&a)
    )
    .is_err());
    assert!(local_validate(&LocalShare::new("Other", "/srv/b", Access::Guest), &[a]).is_ok());
}

#[test]
fn samba_account_names() {
    for ok in ["docshare", "_x", "a-b_c9", "a", &"a".repeat(32)] {
        assert!(SambaUser::new(ok).is_ok(), "{ok}");
    }
    for bad in [
        "",
        "Docs",
        "9a",
        "-a",
        "a b",
        "é",
        "a.b",
        "a:b",
        "a/b",
        &"a".repeat(33),
        "a\n",
    ] {
        assert!(SambaUser::new(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_new_dedicated_account_needs_a_valid_password_and_a_free_name() {
    let mut b = load(&NixosTree::fresh_install());
    let acct = |n: &str| Access::Dedicated {
        account: SambaUser::new(n).unwrap(),
    };
    let share = |a: &str| LocalShare::new("Docs", "/srv/docs", acct(a));
    // Sans mot de passe : refusé. Avec un mot de passe vide : refusé.
    assert!(b.features_mut().local.add(share("docshare"), None).is_err());
    assert!(b
        .features_mut()
        .local
        .add(share("docshare"), Some(SecretString::from(String::new())))
        .is_err());
    // Nom d'un compte système : refusé (alice existe dans l'environnement simulé).
    let pw = || Some(SecretString::from("pw".to_owned()));
    assert!(b.features_mut().local.add(share("alice"), pw()).is_err());
    assert!(b.features_mut().local.add(share("docshare"), pw()).is_ok());
    // Deux partages ne partagent pas un compte.
    let other = LocalShare::new("Other", "/srv/o", acct("docshare"));
    assert!(b.features_mut().local.add(other, pw()).is_err());
    assert!(b.validate().is_ok());
}

// ------------------------ fichier d'identifiants à créer ---------------------

#[test]
fn credentials_file_names_and_request() {
    for ok in ["nas", "smb-credentials", "a.b_c", "_x", "9"] {
        assert_eq!(name_problem(ok), None, "{ok}");
    }
    for bad in [
        "",
        "../x",
        "a/b",
        "/etc/nixos/x",
        ".hidden",
        "a b",
        "é",
        "-x",
        &"a".repeat(101),
    ] {
        assert!(name_problem(bad).is_some(), "{bad:?}");
    }
    let req = |n: &str, u: &str, d: &str, p: &str| CredentialsRequest {
        name: n.into(),
        username: u.into(),
        domain: d.into(),
        password: SecretString::from(p.to_owned()),
    };
    assert!(req("nas", "alice", "HOME", "pw").problems().is_empty());
    assert_eq!(
        req("nas", "alice", "", "pw").path(),
        "/etc/samba/credentials/nas"
    );
    assert!(!req("nas", "", "", "pw").problems().is_empty());
    assert!(!req("nas", "a\nb", "", "pw").problems().is_empty());
    assert!(!req("nas", "a", "H\nOME", "pw").problems().is_empty());
    assert!(!req("nas", "a", "", "").problems().is_empty());
    assert!(!req("nas", "a", "", "p\nw").problems().is_empty());
    assert!(!req("../x", "a", "", "pw").problems().is_empty());
}

// ------------------------- signets et raccourcis (§5.7) ----------------------

fn entry(path: &str, label: &str, desktop: bool) -> Entry {
    Entry {
        mount_path: path.into(),
        label: label.into(),
        desktop,
    }
}

#[test]
fn bookmark_plan_is_minimal_and_targeted() {
    let a = [entry("/media/a", "A", true)];
    assert!(plan(&a, &a).is_empty());
    // Ajout, suppression, renommage : opérations ciblées, jamais la liste entière.
    let before = [entry("/media/a", "A", true), entry("/media/b", "B", false)];
    let after = [
        entry("/media/b", "Bee", false),
        entry("/media/c", "C", true),
    ];
    let ops = plan(&before, &after);
    assert!(ops.contains(&UserOp::RemoveBookmark {
        uri: "file:///media/a".into()
    }));
    assert!(ops.contains(&UserOp::RemoveShortcut { name: "A".into() }));
    assert!(ops.contains(&UserOp::AddBookmark {
        uri: "file:///media/b".into(),
        label: "Bee".into()
    }));
    assert!(ops.contains(&UserOp::AddBookmark {
        uri: "file:///media/c".into(),
        label: "C".into()
    }));
    assert!(ops.contains(&UserOp::AddShortcut {
        name: "C".into(),
        uri: "file:///media/c".into()
    }));
    assert!(!ops
        .iter()
        .any(|o| matches!(o, UserOp::RemoveBookmark { uri } if uri.ends_with("/b"))));
    // Retirer le raccourci sans toucher au signet.
    let ops = plan(
        &[entry("/media/a", "A", true)],
        &[entry("/media/a", "A", false)],
    );
    assert_eq!(ops, [UserOp::RemoveShortcut { name: "A".into() }]);
    assert_eq!(uri_of("/media/a b"), "file:///media/a b");
}

#[test]
fn bookmark_operations_apply_on_gtk_and_kde_desktops() {
    for desktop in [
        Desktop::Gnome,
        Desktop::Plasma,
        Desktop::Other("XFCE".into()),
        Desktop::Unknown,
    ] {
        let d = FakeDesktop::new(desktop.clone());
        let ops = plan(&[], &[entry("/media/nas", "NAS", true)]);
        assert!(apply_user_ops(&d, &ops).is_empty(), "{desktop:?}");
        assert_eq!(
            d.bookmarks().get("file:///media/nas").map(String::as_str),
            Some("NAS")
        );
        assert_eq!(
            d.shortcuts().get("NAS").map(String::as_str),
            Some("file:///media/nas")
        );
        // Idempotent : refaire ne duplique rien.
        assert!(apply_user_ops(&d, &ops).is_empty());
        assert_eq!(d.bookmarks().len(), 1);
        let undo = plan(&[entry("/media/nas", "NAS", true)], &[]);
        assert!(apply_user_ops(&d, &undo).is_empty());
        assert!(d.bookmarks().is_empty() && d.shortcuts().is_empty());
    }
}

#[test]
fn a_desktop_failure_is_reported_and_does_not_stop_the_other_operations() {
    let d = FakeDesktop::default();
    d.fail(PortError::Io {
        path: "/home/glfuser/.config".into(),
        message: "read-only".into(),
    });
    let ops = plan(
        &[],
        &[entry("/media/a", "A", true), entry("/media/b", "B", false)],
    );
    let failures = apply_user_ops(&d, &ops);
    assert_eq!(failures.len(), ops.len());
    assert_eq!(d.calls().len(), ops.len(), "chaque opération est tentée");
}

/// Une application réussie met à jour signets et raccourcis, côté utilisateur,
/// pendant le rechargement qui suit (§5.7) ; un échec devient un avertissement.
#[test]
fn bookmarks_follow_a_successful_apply_only() {
    let base = NixosTree::fresh_install();
    let t = TestPorts::with_tree(&base);
    let mut b = glfos_panel_network_shares::backend(&t.ports());
    let data = b.load_job()().unwrap();
    b.on_loaded(data).unwrap();
    let mut s = share("/media/nas", "//h/s");
    s.show_on_desktop = true;
    b.features_mut().remote.add(s.clone()).unwrap();
    let _ = b.contribution().unwrap();
    // Application non faite (fichiers inchangés) : le rechargement ne touche pas au bureau.
    let data = b.load_job()().unwrap();
    b.on_loaded(data).unwrap();
    assert!(t.desktop.calls().is_empty());
    // Nouveau cycle ; application faite : les fichiers sont écrits, puis le
    // bureau est mis à jour au rechargement.
    b.features_mut().remote.add(s).unwrap();
    let c = b.contribution().unwrap();
    let mut written = base.clone();
    glfos_panel_testkit::apply_ops(&mut written, &c.files).unwrap();
    for (rel, bytes) in written.files() {
        t.fs.insert(t.nixos(rel), bytes);
    }
    let data = b.load_job()().unwrap();
    b.on_loaded(data).unwrap();
    assert_eq!(
        t.desktop
            .bookmarks()
            .get("file:///media/nas")
            .map(String::as_str),
        Some("NAS")
    );
    assert_eq!(t.desktop.shortcuts().len(), 1);
    // Un deuxième rechargement ne refait rien.
    let n = t.desktop.calls().len();
    let data = b.load_job()().unwrap();
    b.on_loaded(data).unwrap();
    assert_eq!(t.desktop.calls().len(), n);
}

#[test]
fn a_desktop_failure_after_apply_is_a_warning_not_an_error() {
    let base = NixosTree::fresh_install();
    let t = TestPorts::with_tree(&base);
    t.desktop.fail(PortError::Io {
        path: "/home/glfuser".into(),
        message: "read-only".into(),
    });
    let mut b = glfos_panel_network_shares::backend(&t.ports());
    let data = b.load_job()().unwrap();
    b.on_loaded(data).unwrap();
    b.features_mut()
        .remote
        .add(share("/media/nas", "//h/s"))
        .unwrap();
    let c = b.contribution().unwrap();
    let mut written = base;
    glfos_panel_testkit::apply_ops(&mut written, &c.files).unwrap();
    for (rel, bytes) in written.files() {
        t.fs.insert(t.nixos(rel), bytes);
    }
    let data = b.load_job()().unwrap();
    b.on_loaded(data).unwrap();
    assert!(matches!(
        b.availability(),
        glfos_panel_api::Availability::Available
    ));
    assert!(b
        .health()
        .iter()
        .any(|i| i.severity == glfos_panel_api::Severity::Warning));
}

#[test]
fn user_actions_never_run_as_root_or_touch_system_files() {
    // Le panneau ne produit aucune action root pour les signets : seules les
    // actions de comptes Samba existent, et aucune n'est émise ici.
    let mut b = load(&NixosTree::fresh_install());
    let mut s = share("/media/nas", "//h/s");
    s.show_on_desktop = true;
    b.features_mut().remote.add(s).unwrap();
    let c = b.contribution().unwrap();
    assert!(c.actions.is_empty());
    assert!(c.files.iter().all(|f| f
        .path()
        .as_str()
        .starts_with("customConfig/GLF-Apps/network-shares/")));
    let _ = DesktopCall::AddBookmark(String::new(), String::new());
}

// ---------------------------------------------------------------------------
// BUG-QA-03-004 (part Partages réseau) : octet NUL dans un fichier lu
// ---------------------------------------------------------------------------

#[test]
fn a_nul_or_binary_samba_nix_gives_degraded_never_a_write() {
    for content in [
        &b"{ lib, pkgs, ... }: {\n  x = \"a\0b\";\n}\n"[..],
        &[0u8, 159, 146, 150, 0, 1][..],
    ] {
        let tree =
            glfos_panel_testkit::NixosTree::fresh_install().with_file(LEGACY_CLIENT, content);
        let t = glfos_panel_testkit::TestPorts::with_tree(&tree);
        let mut b = glfos_panel_network_shares::backend(&t.ports());
        let data = b.load_job()().unwrap();
        b.on_loaded(data).unwrap();
        // Degraded (jamais « Loading… »), et rien n'est écrit.
        assert!(matches!(
            b.contribution(),
            Err(glfos_panel_api::PanelError::Degraded(_))
        ));
    }
}
