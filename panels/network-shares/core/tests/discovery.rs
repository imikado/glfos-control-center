//! Découverte du réseau : doublures de `mdns-sd` (le port `HostBrowser`, aucun
//! paquet multicast n'est émis) et sorties de `smbclient -L -g` rejouées par un
//! faux programme (`fixtures/smbclient/`). Serveur sans partage, accès refusé,
//! délai dépassé, noms accentués, hôtes hostiles.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::type_complexity
)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::*;
use glfos_panel_network_shares::credentials::infrastructure::MemoryCredentialsStore;
use glfos_panel_network_shares::discovery::domain::{
    classify_smbclient_error, parse_smbclient_listing, visible_shares, Auth, HostBrowser,
    ListError, SambaHost, ShareLister,
};
use glfos_panel_network_shares::discovery::infrastructure::SmbclientLister;
use glfos_panel_network_shares::NetworkSharesBackend;
use glfos_panel_testkit::TestPorts;
use secrecy::SecretString;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/smbclient")
            .join(name),
    )
    .unwrap()
}

// ---------------------------------------------------------------------------
// Analyse des sorties
// ---------------------------------------------------------------------------

#[test]
fn the_listing_keeps_disk_shares_with_accented_names() {
    let all = parse_smbclient_listing(&fixture("listing-accents.txt"));
    // Imprimantes, serveurs, groupes de travail et IPC ne sont pas des partages.
    assert_eq!(
        all,
        [
            "photos",
            "Musique é",
            "Vidéos à voir",
            "IPC$",
            "admin$",
            "photos"
        ]
    );
    // Partages spéciaux masqués, doublons retirés, tri sans tenir compte de la casse.
    assert_eq!(
        visible_shares(all),
        ["Musique é", "photos", "Vidéos à voir"]
    );
}

#[test]
fn a_server_without_share_gives_an_empty_list_not_an_error() {
    let all = parse_smbclient_listing(&fixture("listing-empty.txt"));
    assert!(visible_shares(all).is_empty());
    assert!(parse_smbclient_listing("").is_empty());
}

#[test]
fn errors_are_classified() {
    let c = |f: &str| classify_smbclient_error(&fixture(f));
    assert_eq!(c("err-logon-failure.txt"), ListError::AccessDenied);
    assert_eq!(c("err-access-denied.txt"), ListError::AccessDenied);
    assert_eq!(c("err-timeout.txt"), ListError::Unreachable);
    assert_eq!(c("err-refused.txt"), ListError::Unreachable);
    assert_eq!(c("err-unreachable.txt"), ListError::Unreachable);
    assert!(matches!(c("err-other.txt"), ListError::Failed(m) if m.starts_with("Unable")));
    assert!(matches!(classify_smbclient_error(""), ListError::Failed(_)));
}

#[test]
fn malformed_listings_never_panic() {
    for junk in [
        "|||",
        "Disk",
        "Disk|",
        "Disk||x",
        "\0\0",
        "Disk|a\nDisk",
        "é|é|é",
    ] {
        let _ = parse_smbclient_listing(junk);
        let _ = classify_smbclient_error(junk);
    }
}

// ---------------------------------------------------------------------------
// Adaptateur `smbclient` : faux programme, jamais le vrai
// ---------------------------------------------------------------------------

struct FakeSmb {
    dir: glfos_panel_testkit::Sandbox,
}

impl FakeSmb {
    fn new(out: &str, err: &str, code: i32) -> Self {
        let dir = glfos_panel_testkit::Sandbox::new().unwrap();
        let script = dir.root().join("smbclient");
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/smbclient/capture.sh");
        std::fs::copy(src, &script).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = |name: &str| {
            if name.is_empty() {
                String::new()
            } else {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/smbclient")
                    .join(name)
                    .display()
                    .to_string()
            }
        };
        std::fs::write(
            dir.root().join("capture.env"),
            format!(
                "FAKE_LOG='{}'\nFAKE_OUT='{}'\nFAKE_ERR='{}'\nFAKE_CODE={code}\n",
                dir.root().join("calls.log").display(),
                path(out),
                path(err)
            ),
        )
        .unwrap();
        FakeSmb { dir }
    }

    fn lister(&self) -> SmbclientLister {
        SmbclientLister::new(self.dir.root().join("smbclient"))
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.root().join("calls.log")).unwrap_or_default()
    }
}

fn auth(user: &str, password: &str, workgroup: &str) -> Auth {
    Auth {
        username: user.into(),
        password: SecretString::from(password.to_owned()),
        workgroup: workgroup.into(),
    }
}

#[test]
fn the_password_goes_to_smbclient_in_passwd_never_in_arguments() {
    let fake = FakeSmb::new("listing-accents.txt", "", 0);
    let shares = fake
        .lister()
        .list("nas.example", Some(&auth("alice", SENTINEL, "HOME")))
        .unwrap();
    assert_eq!(shares.len(), 6);
    let log = fake.log();
    assert!(
        log.contains("ARGS:-L nas.example -g --timeout=10 -U alice -W HOME\n"),
        "{log}"
    );
    assert!(log.contains(&format!("PASSWD={SENTINEL}\n")), "{log}");
    let args_line = log.lines().find(|l| l.starts_with("ARGS:")).unwrap();
    assert!(!args_line.contains(SENTINEL), "{args_line}");
    // L'entrée standard est fermée : aucun mot de passe n'y passe non plus.
    assert!(log.contains("STDIN:\n"), "{log}");
}

#[test]
fn anonymous_listing_uses_dash_n_and_no_password() {
    let fake = FakeSmb::new("listing-empty.txt", "", 0);
    assert!(fake.lister().list("vide", None).unwrap().is_empty());
    let log = fake.log();
    assert!(log.contains("ARGS:-L vide -g --timeout=10 -N\n"), "{log}");
    assert!(log.contains("PASSWD=<unset>"), "{log}");
}

#[test]
fn failures_of_the_program_are_classified() {
    for (err, want) in [
        ("err-logon-failure.txt", ListError::AccessDenied),
        ("err-timeout.txt", ListError::Unreachable),
        ("err-refused.txt", ListError::Unreachable),
    ] {
        let fake = FakeSmb::new("", err, 1);
        assert_eq!(fake.lister().list("nas", None), Err(want), "{err}");
    }
    // Message d'erreur sur la sortie standard (comportement de certaines versions).
    let fake = FakeSmb::new("err-logon-failure.txt", "", 1);
    assert_eq!(
        fake.lister().list("nas", None),
        Err(ListError::AccessDenied)
    );
}

#[test]
fn a_wrong_password_is_not_echoed_in_the_error() {
    let fake = FakeSmb::new("", "err-logon-failure.txt", 1);
    let err = fake
        .lister()
        .list("nas", Some(&auth("alice", SENTINEL, "")))
        .unwrap_err();
    assert!(!format!("{err:?}").contains(SENTINEL));
}

#[test]
fn hostile_host_names_never_reach_the_program() {
    let fake = FakeSmb::new("listing-empty.txt", "", 0);
    for host in ["", "-N", "--help", "-U root", "a b", "a\tb", "nas\n-N"] {
        assert!(
            matches!(fake.lister().list(host, None), Err(ListError::Failed(_))),
            "{host:?}"
        );
    }
    assert_eq!(fake.log(), "", "le programme ne devait pas être lancé");
}

#[test]
fn a_user_name_starting_with_a_dash_stays_a_value_of_dash_u() {
    let fake = FakeSmb::new("listing-empty.txt", "", 0);
    let _ = fake.lister().list("nas", Some(&auth("-N", "pw", "")));
    let log = fake.log();
    assert!(log.contains("-U -N"), "{log}");
}

#[test]
fn a_missing_program_is_reported_as_unavailable() {
    let lister = SmbclientLister::new(PathBuf::from("/nonexistent/dir/smbclient"));
    assert!(matches!(
        lister.list("nas", None),
        Err(ListError::Unavailable(_))
    ));
}

// ---------------------------------------------------------------------------
// Tâches du panneau avec des doublures de `mdns-sd` et de `smbclient`
// ---------------------------------------------------------------------------

struct FakeBrowser(Result<Vec<SambaHost>, ListError>);

impl HostBrowser for FakeBrowser {
    fn discover(&self) -> Result<Vec<SambaHost>, ListError> {
        self.0.clone()
    }
}

#[derive(Default)]
struct Recorder(
    Mutex<Vec<(String, Option<(String, String, String)>)>>,
    Option<ListError>,
);

impl ShareLister for Recorder {
    fn list(&self, host: &str, auth: Option<&Auth>) -> Result<Vec<String>, ListError> {
        use secrecy::ExposeSecret;
        self.0.lock().unwrap().push((
            host.to_owned(),
            auth.map(|a| {
                (
                    a.username.clone(),
                    a.password.expose_secret().to_owned(),
                    a.workgroup.clone(),
                )
            }),
        ));
        match &self.1 {
            Some(e) => Err(e.clone()),
            None => Ok(vec!["b".into(), "A$".into(), "a".into()]),
        }
    }
}

fn backend_with(
    t: &TestPorts,
    browser: Result<Vec<SambaHost>, ListError>,
    lister: Arc<Recorder>,
) -> NetworkSharesBackend {
    NetworkSharesBackend::with_adapters(
        t.ports(),
        Arc::new(MemoryCredentialsStore::default()),
        Arc::new(FakeBrowser(browser)),
        lister,
    )
}

#[test]
fn discovered_servers_are_sorted_without_regard_to_case() {
    let t = TestPorts::new();
    let host = |n: &str| SambaHost {
        name: n.into(),
        hostname: format!("{n}.local"),
        address: "192.0.2.1".into(),
    };
    let b = backend_with(&t, Ok(vec![host("zeta"), host("Alpha")]), Arc::default());
    let names: Vec<_> = b.discover_job()()
        .unwrap()
        .into_iter()
        .map(|h| h.name)
        .collect();
    assert_eq!(names, ["Alpha", "zeta"]);
    // Pas de serveur : liste vide, pas d'erreur ; échec mDNS : propagé tel quel.
    assert!(
        backend_with(&t, Ok(vec![]), Arc::default()).discover_job()()
            .unwrap()
            .is_empty()
    );
    let down = backend_with(
        &t,
        Err(ListError::Unavailable("mdns".into())),
        Arc::default(),
    );
    assert_eq!(
        down.discover_job()(),
        Err(ListError::Unavailable("mdns".into()))
    );
}

#[test]
fn listing_with_a_credentials_file_of_the_user() {
    let t = TestPorts::new();
    t.fs.insert(
        t.paths.resolve(Path::new("/home/glfuser/.smb")),
        "user=alice\npass=p=ss\nworkgroup=HOME\n",
    );
    let rec = Arc::new(Recorder::default());
    let b = backend_with(&t, Ok(vec![]), rec.clone());
    let shares = b.list_shares_job(
        "nas".into(),
        String::new(),
        SecretString::from(String::new()),
        "/home/glfuser/.smb".into(),
    )()
    .unwrap();
    assert_eq!(shares, ["a", "b"]);
    assert_eq!(
        rec.0.lock().unwrap()[0].1,
        Some(("alice".into(), "p=ss".into(), "HOME".into()))
    );
}

#[test]
fn a_root_only_credentials_file_asks_for_a_typed_login() {
    // `/etc/samba/credentials/*` (0600, root) n'est pas lisible par l'utilisateur.
    let t = TestPorts::new();
    let rec = Arc::new(Recorder::default());
    let b = backend_with(&t, Ok(vec![]), rec.clone());
    let r = b.list_shares_job(
        "nas".into(),
        String::new(),
        SecretString::from(String::new()),
        "/etc/samba/credentials/nas".into(),
    )();
    assert_eq!(r, Err(ListError::AccessDenied));
    assert!(
        rec.0.lock().unwrap().is_empty(),
        "smbclient ne doit pas être lancé"
    );
    // Avec une saisie : elle l'emporte et le fichier n'est pas nécessaire.
    let ok = b.list_shares_job(
        "nas".into(),
        "OFFICE\\bob".into(),
        SecretString::from("secret".to_owned()),
        "/etc/samba/credentials/nas".into(),
    )();
    assert!(ok.is_ok());
    assert_eq!(
        rec.0.lock().unwrap()[0].1,
        Some(("bob".into(), "secret".into(), "OFFICE".into()))
    );
}

#[test]
fn errors_of_the_lister_reach_the_caller() {
    let t = TestPorts::new();
    for e in [
        ListError::AccessDenied,
        ListError::Unreachable,
        ListError::Timeout,
    ] {
        let rec = Arc::new(Recorder(Mutex::default(), Some(e.clone())));
        let b = backend_with(&t, Ok(vec![]), rec);
        assert_eq!(
            b.list_shares_job(
                "nas".into(),
                String::new(),
                SecretString::from(String::new()),
                String::new()
            )(),
            Err(e)
        );
    }
}

#[test]
fn demo_mode_lists_without_any_network() {
    use glfos_panel_network_shares::backend;
    let t = TestPorts::new().demo_mode();
    let b = backend(&t.ports());
    // Le panneau en mode démonstration n'a pas d'accès à `NetworkSharesBackend`
    // typé ici ; on passe par le type concret.
    let concrete = NetworkSharesBackend::new(t.ports());
    let hosts = concrete.discover_job()().unwrap();
    assert!(hosts.iter().all(|h| h.address.starts_with("192.0.2.")));
    drop(b);
}

// ---------------------------------------------------------------------------
// BUG-QA-03-006 : sortie non UTF-8 ou trop longue
// ---------------------------------------------------------------------------

#[test]
fn a_share_name_that_is_not_utf8_does_not_hide_the_other_shares() {
    let fake = FakeSmb::new("", "", 0);
    let out = fake.dir.root().join("out.bin");
    std::fs::write(&out, b"Disk|ok|c\nDisk|bad\xff\xfename|c\nDisk|fin|c\n").unwrap();
    let env = fake.dir.root().join("capture.env");
    let text = std::fs::read_to_string(&env).unwrap();
    std::fs::write(
        &env,
        text.replace("FAKE_OUT=''", &format!("FAKE_OUT='{}'", out.display())),
    )
    .unwrap();
    let shares = fake.lister().list("nas", None).unwrap();
    assert_eq!(shares.len(), 3, "{shares:?}");
}

#[test]
fn a_huge_listing_is_an_error_not_a_giant_list() {
    let fake = FakeSmb::new("", "", 0);
    let out = fake.dir.root().join("big.txt");
    std::fs::write(&out, "Disk|share|c\n".repeat(200_000)).unwrap();
    let env = fake.dir.root().join("capture.env");
    let text = std::fs::read_to_string(&env).unwrap();
    std::fs::write(
        &env,
        text.replace("FAKE_OUT=''", &format!("FAKE_OUT='{}'", out.display())),
    )
    .unwrap();
    assert!(matches!(
        fake.lister().list("nas", None),
        Err(ListError::Failed(_))
    ));
}
