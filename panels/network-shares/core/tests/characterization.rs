//! Caractérisation de glfos-nix-samba : chaque fichier de `tests/corpus/samba/`
//! lu par le panneau donne le même résultat que l'ancienne application
//! (`expected/legacy/glfos-nix-samba/`), sauf les écarts voulus listés dans
//! `panels/network-shares/README.md` et dans les constantes `DEVIATIONS`.
//! Les trois bogues hérités (TEST-00, `tests/corpus/README.md`) sont testés
//! pour ne pas être reproduits.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

mod common;

use std::collections::BTreeSet;

use common::*;
use glfos_nix::NixDocument;
use glfos_panel_api::{Availability, FileOp, PanelBackend};
use glfos_panel_network_shares::local::domain::{Access, LocalShare};
use glfos_panel_network_shares::local::infrastructure::read as read_server;
use glfos_panel_network_shares::remote::domain::{RemoteShare, IMPOSED_OPTIONS};
use glfos_panel_network_shares::remote::infrastructure::read as read_client;
use glfos_panel_testkit::{corpus, NixosTree};
use serde_json::Value;

const PARSE: [&str; 8] = [
    "nix-samba-generated-creds-under-etc-nixos",
    "nix-samba-generated-remote-shares",
    "nix-samba-generated-server-dedicated-user",
    "samba-hand-edited-uses-lib",
    "samba-initial-empty",
    "samba-mixed-non-cifs",
    "samba-server-initial",
    "samba_setup",
];

/// Écarts voulus : fichier -> raison (README du panneau).
/// `default.nix` refusés (mode dégradé) à la migration : fichier -> raison.
const DEFAULT_REFUSED: [&str; 1] = ["body-mkmerge"];

const DEVIATIONS: [(&str, &str); 2] = [
    (
        "samba-hand-edited-uses-lib",
        "`lib.mkIf` autour d'un montage : l'ancienne application repartait d'une configuration VIDE ; le panneau passe en mode dégradé sans rien écrire",
    ),
    (
        "samba-mixed-non-cifs",
        "montage NFS : l'ancienne application le perdait à la réécriture ; le panneau passe en mode dégradé sans rien écrire",
    ),
];

fn legacy(rel: &str) -> Value {
    corpus::legacy_expected("glfos-nix-samba", rel).unwrap()
}

fn text(name: &str) -> String {
    corpus::read(&format!("samba/{name}.nix")).unwrap()
}

fn deviation(name: &str) -> Option<&'static str> {
    DEVIATIONS.iter().find(|(n, _)| *n == name).map(|(_, r)| *r)
}

/// Options propres à l'utilisateur : sans les options imposées ni
/// `x-systemd.automount` (le panneau l'ajoute toujours, README).
fn user_options<I: IntoIterator<Item = String>>(options: I) -> BTreeSet<String> {
    options
        .into_iter()
        .filter(|o| !IMPOSED_OPTIONS.contains(&o.as_str()) && o != "x-systemd.automount")
        .collect()
}

fn legacy_options(share: &Value) -> BTreeSet<String> {
    user_options(
        share["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o.as_str().unwrap().to_owned()),
    )
}

#[test]
fn every_corpus_file_is_covered() {
    let listed: BTreeSet<String> = corpus::list("samba")
        .unwrap()
        .into_iter()
        .filter_map(|f| {
            f.strip_prefix("samba/")
                .and_then(|n| n.strip_suffix(".nix"))
                .map(str::to_owned)
        })
        .collect();
    let covered: BTreeSet<String> = PARSE.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(listed, covered);
}

#[test]
fn client_files_are_read_like_the_old_application() {
    for name in PARSE {
        let expected = legacy(&format!("parse/{name}.json"));
        let parsed = read_client(&text(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let legacy_shares = expected["remote_shares"].as_array().unwrap();
        if deviation(name).is_some() {
            continue; // testé séparément ci-dessous
        }
        assert!(
            parsed.foreign.is_empty() || name.contains("server"),
            "{name}: inconnu {:?}",
            parsed.foreign
        );
        assert_eq!(parsed.shares.len(), legacy_shares.len(), "{name}");
        for (got, want) in parsed.shares.iter().zip(legacy_shares) {
            assert_eq!(got.mount_path, want["path"].as_str().unwrap(), "{name}");
            assert_eq!(got.address, want["remote_path"].as_str().unwrap(), "{name}");
            assert_eq!(
                user_options(got.options()),
                legacy_options(want),
                "{name}: options"
            );
        }
    }
}

#[test]
fn server_files_are_read_like_the_old_application() {
    for name in PARSE {
        let expected = legacy(&format!("parse/{name}.json"));
        let want_shares = expected
            .get("local_shares")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let source = text(name);
        // Seuls les fichiers de serveur sont lus comme tels.
        if !source.contains("services.samba") {
            assert!(want_shares.is_empty(), "{name}");
            continue;
        }
        let parsed = read_server(&source).unwrap();
        assert!(parsed.foreign.is_empty(), "{name}: {:?}", parsed.foreign);
        assert_eq!(parsed.shares.len(), want_shares.len(), "{name}");
        for want in &want_shares {
            let got = parsed
                .shares
                .iter()
                .find(|s| s.name == want["name"].as_str().unwrap())
                .unwrap();
            assert_eq!(got.path, want["path"].as_str().unwrap());
            assert_eq!(got.comment, want["comment"].as_str().unwrap());
            assert_eq!(got.read_only, want["read_only"].as_bool().unwrap());
            assert_eq!(got.force_user, want["force_user"].as_str().unwrap());
            assert_eq!(
                matches!(got.access, Access::Guest),
                want["guest_ok"].as_bool().unwrap()
            );
            let dedicated = want["dedicated_user"].as_str().unwrap();
            assert_eq!(
                got.dedicated_account().map_or("", |a| a.as_str()),
                dedicated
            );
            if let Access::Users { users } = &got.access {
                let valid: Vec<&str> = want["valid_users"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|u| u.as_str().unwrap())
                    .collect();
                assert_eq!(users.iter().map(String::as_str).collect::<Vec<_>>(), valid);
            }
        }
    }
}

/// Un `samba.nix` du corpus posé à la place du fichier géré du panneau.
fn managed_client(name: &str) -> NixosTree {
    NixosTree::fresh_install().with_file(NIX, text(name))
}

#[test]
fn deviations_are_degraded_and_never_emptied() {
    for (name, why) in DEVIATIONS {
        let b = load(&managed_client(name));
        assert!(
            matches!(b.availability(), Availability::Degraded(_)),
            "{name} ({why}) : {:?}",
            b.availability()
        );
        assert!(
            b.contribution().is_err(),
            "{name}: aucune écriture en mode dégradé"
        );
    }
}

/// Bogue hérité : les options imposées étaient ajoutées une seconde fois à
/// chaque relecture (`samba-mixed-non-cifs`).
#[test]
fn imposed_options_are_not_duplicated_on_reread() {
    let expected = legacy("parse/samba-mixed-non-cifs.json");
    let legacy_opts = expected["remote_shares"][0]["options"].as_array().unwrap();
    assert!(
        legacy_opts.iter().filter(|o| *o == "nofail").count() > 1,
        "le corpus doit reproduire le défaut hérité"
    );
    let parsed = read_client(&text("samba-mixed-non-cifs")).unwrap();
    let share = &parsed.shares[0];
    for imposed in IMPOSED_OPTIONS {
        assert_eq!(
            share.options().iter().filter(|o| *o == imposed).count(),
            1,
            "{imposed}"
        );
    }
    // Enregistrer dix fois ne change rien : relecture du fichier écrit.
    let mut share = share.clone();
    for _ in 0..10 {
        share = RemoteShare::new(&share.mount_path, &share.label, &share.address)
            .with_options(&share.options());
    }
    assert_eq!(share.options(), parsed.shares[0].options());
    // Au travers du panneau : le fichier réécrit contient une fois chaque option.
    let mut b = load(&NixosTree::fresh_install());
    b.features_mut()
        .remote
        .add(parsed.shares[0].clone())
        .unwrap();
    let mut tree = apply(&NixosTree::fresh_install(), &b);
    for _ in 0..3 {
        let mut again = load(&tree);
        let items = again.features().remote.items().to_vec();
        let edited = items[0].clone();
        again.features_mut().remote.update(0, edited).unwrap();
        tree = apply(&tree, &again);
    }
    let nix = tree.get_str(NIX).unwrap();
    assert_eq!(nix.matches("\"nofail\"").count(), 1, "{nix}");
    assert_eq!(nix.matches("\"x-gvfs-hide\"").count(), 1, "{nix}");
}

/// Bogue hérité : un fichier qui utilise `lib` ou `pkgs` donnait une
/// configuration vide (`samba_setup.nix`).
#[test]
fn files_using_lib_and_pkgs_are_read_not_emptied() {
    let setup = text("samba_setup");
    assert!(setup.contains("lib.getBin pkgs.cifs-utils"));
    let parsed = read_client(&setup).unwrap();
    assert!(parsed.foreign.is_empty(), "{:?}", parsed.foreign);
    assert!(parsed.shares.is_empty());
    // Les prérequis sont reconnus (ils étaient perdus par l'évaluation factice).
    assert!(
        glfos_panel_network_shares::requirements::domain::missing(&setup)
            .unwrap()
            .is_empty()
    );
    // Un montage dans un fichier qui prend `lib`, `config`, `pkgs` : lu.
    let with_args = "{ lib, config, pkgs, ... }:\n{\n  environment.systemPackages = [ pkgs.cifs-utils ];\n  fileSystems.\"/media/x\" = {\n    device = \"//h/s\";\n    fsType = \"cifs\";\n    options = [ \"nofail\" ];\n  };\n}\n";
    let parsed = read_client(with_args).unwrap();
    assert_eq!(parsed.shares.len(), 1);
    assert!(parsed.foreign.is_empty());
}

#[test]
fn credentials_under_etc_nixos_are_flagged_with_the_migration_target() {
    let b = load(&managed_client("nix-samba-generated-creds-under-etc-nixos"));
    let health = b.health();
    let leak = health
        .iter()
        .find(|i| format!("{i:?}").contains("Nix store"))
        .expect("avertissement de fuite");
    let shown = format!("{leak:?}");
    assert!(shown.contains("/etc/nixos/smb-credentials"), "{shown}");
    assert!(shown.contains("/etc/samba/credentials"), "{shown}");
    // La lecture est fidèle : rien n'est modifié sans demande.
    assert!(!b.has_pending_changes() || b.contribution().is_ok());
    // Ajouter un tel chemin est refusé.
    let mut b = load(&NixosTree::fresh_install());
    let mut share = RemoteShare::new("/media/n", "n", "//h/s");
    share.credentials = "/etc/nixos/smb-credentials".into();
    assert!(b.features_mut().remote.add(share).is_err());
}

// ---------------------------------------------------------------------------
// generate/ : scénarios de TEST-00
// ---------------------------------------------------------------------------

fn scenario(name: &str) -> Value {
    serde_json::from_str(&corpus::read(&format!("scenarios/samba/{name}.json")).unwrap()).unwrap()
}

fn remote_of(entry: &Value) -> RemoteShare {
    let options: Vec<String> = entry["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o.as_str().unwrap().to_owned())
        .collect();
    let mut share = RemoteShare::new(
        entry["path"].as_str().unwrap(),
        entry["label"].as_str().unwrap(),
        entry["remote_path"].as_str().unwrap(),
    )
    .with_options(&options);
    share.show_on_desktop = entry["show_on_desktop"].as_bool().unwrap_or(false);
    share
}

fn generated_client(name: &str) -> (Vec<RemoteShare>, String) {
    let sc = scenario(name);
    let shares: Vec<RemoteShare> = sc["remote_shares"]
        .as_array()
        .unwrap()
        .iter()
        .map(remote_of)
        .collect();
    let mut b = load(&NixosTree::fresh_install());
    for s in &shares {
        b.features_mut().remote.add(s.clone()).unwrap();
    }
    let c = b.contribution().unwrap();
    (
        shares,
        written(&c.files, "network-shares/samba.nix").unwrap(),
    )
}

#[test]
fn generated_client_files_match_the_old_ones() {
    for name in ["remote-shares", "remote-creds-under-etc-nixos"] {
        if name == "remote-creds-under-etc-nixos" {
            continue; // refusé par le panneau : voir le test suivant
        }
        let expected = legacy(&format!("generate/{name}.json"));
        let (shares, nix) = generated_client(name);
        NixDocument::parse(&nix).unwrap();
        let reread = read_client(&nix).unwrap();
        assert!(reread.foreign.is_empty());
        let old = read_client(expected["samba_nix"].as_str().unwrap()).unwrap();
        assert_eq!(reread.shares.len(), old.shares.len(), "{name}");
        for (new, old) in reread.shares.iter().zip(&old.shares) {
            assert_eq!(new.mount_path, old.mount_path);
            assert_eq!(new.address, old.address);
            assert_eq!(
                user_options(new.options()),
                user_options(old.options()),
                "{name}"
            );
            // Options imposées : toutes présentes, une seule fois.
            for imposed in IMPOSED_OPTIONS {
                assert_eq!(new.options().iter().filter(|o| *o == imposed).count(), 1);
            }
        }
        assert_eq!(reread.shares.len(), shares.len());
    }
}

#[test]
fn generated_client_adds_automount_in_boot_mode() {
    // Écart voulu (README) : « au démarrage » ajoute `x-systemd.automount`.
    let (_, nix) = generated_client("remote-shares");
    assert_eq!(nix.matches("x-systemd.automount").count(), 2, "{nix}");
}

#[test]
fn credentials_under_etc_nixos_scenario_is_refused_by_the_panel() {
    let sc = scenario("remote-creds-under-etc-nixos");
    let share = remote_of(&sc["remote_shares"][0]);
    let mut b = load(&NixosTree::fresh_install());
    assert!(b.features_mut().remote.add(share).is_err());
}

/// Bogue hérité : guillemet, `${` et antislash donnaient un Nix invalide.
#[test]
fn special_characters_give_valid_nix() {
    let expected = legacy("generate/remote-special-characters.json");
    assert_eq!(expected["samba_nix_parses"], false, "défaut hérité");
    let (shares, nix) = generated_client("remote-special-characters");
    NixDocument::parse(&nix).unwrap_or_else(|e| panic!("{e}\n{nix}"));
    assert!(nix.contains("\\${x}"), "interpolation non échappée\n{nix}");
    let reread = read_client(&nix).unwrap();
    assert_eq!(reread.shares[0].mount_path, shares[0].mount_path);
    assert_eq!(reread.shares[0].address, shares[0].address);
}

fn local_of(entry: &Value) -> (LocalShare, Option<String>) {
    let name = entry["name"].as_str().unwrap();
    let path = entry["path"].as_str().unwrap();
    let owner = entry["force_user"].as_str().unwrap_or("");
    let access = if let Some(account) = entry.get("dedicated_user").and_then(Value::as_str) {
        Access::Dedicated {
            account: glfos_panel_network_shares::shared::SambaUser::new(account).unwrap(),
        }
    } else if entry["guest_ok"].as_bool().unwrap_or(false) {
        Access::Guest
    } else {
        Access::Users {
            users: entry["valid_users"]
                .as_array()
                .unwrap()
                .iter()
                .map(|u| u.as_str().unwrap().to_owned())
                .collect(),
        }
    };
    let mut share = LocalShare::new(name, path, access);
    share.comment = entry["comment"].as_str().unwrap_or("").to_owned();
    share.read_only = entry["read_only"].as_bool().unwrap();
    if !owner.is_empty() && !matches!(share.access, Access::Users { .. }) {
        share.force_user = owner.to_owned();
    }
    (
        share,
        entry
            .get("dedicated_password")
            .and_then(Value::as_str)
            .map(str::to_owned),
    )
}

#[test]
fn generated_server_files_match_the_old_ones() {
    for name in ["local-shares", "local-shares-empty"] {
        let expected = legacy(&format!("generate/{name}.json"));
        let sc = scenario(name);
        let mut b = load(&NixosTree::fresh_install());
        for entry in sc["local_shares"].as_array().unwrap() {
            let (share, password) = local_of(entry);
            b.features_mut()
                .local
                .add(share, password.map(secrecy::SecretString::from))
                .unwrap();
        }
        let c = b.contribution();
        let old = read_server(expected["samba_server_nix"].as_str().unwrap()).unwrap();
        if old.shares.is_empty() {
            // Serveur sans partage : le panneau n'écrit pas de samba-server.nix.
            let c = c.unwrap();
            assert!(written(&c.files, "samba-server.nix").is_none());
            continue;
        }
        let c = c.unwrap();
        let nix = written(&c.files, "samba-server.nix").unwrap();
        NixDocument::parse(&nix).unwrap();
        let new = read_server(&nix).unwrap();
        assert!(new.foreign.is_empty());
        let key = |s: &LocalShare| s.name.clone();
        let mut a = new.shares.clone();
        let mut o = old.shares.clone();
        a.sort_by_key(key);
        o.sort_by_key(key);
        assert_eq!(a, o, "{name}");
        // Le mot de passe de test de la fixture n'est écrit nulle part.
        assert!(!nix.contains("secret-de-test"));
        assert!(!written(&c.files, "settings.json")
            .unwrap()
            .contains("secret-de-test"));
    }
}

// ---------------------------------------------------------------------------
// requirements/ : imports dans customConfig/default.nix
// ---------------------------------------------------------------------------

#[test]
fn legacy_samba_imports_are_detected_like_the_old_application() {
    let mut checked = 0;
    for file in corpus::list("customConfig-default").unwrap() {
        let name = file
            .strip_prefix("customConfig-default/")
            .and_then(|n| n.strip_suffix(".nix"))
            .unwrap()
            .to_owned();
        let expected = legacy(&format!("requirements/{name}.json"));
        let has = expected["has_samba_imports"].as_bool().unwrap();
        let tree = NixosTree::fresh_install()
            .with_file(LEGACY_CLIENT, "{}\n")
            .with_corpus_file("customConfig/default.nix", &file)
            .unwrap();
        let b = load(&tree);
        let migrations = b.migrations();
        if DEFAULT_REFUSED.contains(&name.as_str()) {
            // Écart voulu : un `default.nix` dont le corps n'est pas un attribut
            // simple est refusé proprement (mode dégradé), jamais modifié.
            assert!(migrations.is_empty(), "{name}");
            assert!(
                matches!(b.availability(), Availability::Degraded(_)),
                "{name}"
            );
            assert!(b.contribution().is_err());
            continue;
        }
        assert_eq!(migrations.len(), 1, "{name}");
        let ops = migrations[0].operations(&[]).unwrap();
        let removed = ops
            .iter()
            .filter(|o| matches!(o, FileOp::RemoveImport { .. }))
            .count();
        if name == "unusual-formatting-traps" {
            // Écart voulu : l'ancienne application voyait des imports dans une
            // chaîne et un commentaire (faux positif) ; l'arbre syntaxique non.
            assert!(has);
            assert_eq!(removed, 0);
        } else {
            assert_eq!(removed > 0, has, "{name}");
        }
        checked += 1;
    }
    assert_eq!(checked + DEFAULT_REFUSED.len(), 14);
}
