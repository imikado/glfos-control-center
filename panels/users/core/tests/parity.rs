//! Parité avec glf-customizer, partie Utilisateurs (`application/state.rs`,
//! `domain/accounts.rs`, `infrastructure/accounts.rs::plan_*`) et comportement du
//! panneau sur le corpus. Les actions root sont dans `privileged.rs`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]
mod common;

use common::*;
use glfos_panel_api::{Availability, PanelBackend, RebuildMode};
use glfos_panel_testkit::{insta, snapshot};
use glfos_panel_users::accounts::domain::{AccountKind, CreateError, NameProblem, Undeletable};

fn rows(b: &glfos_panel_users::Backend) -> Vec<(String, AccountKind)> {
    b.features()
        .accounts
        .rows()
        .into_iter()
        .map(|r| (r.name, r.kind))
        .collect()
}

/// application/state.rs::rows_groups_and_deletion_rules
#[test]
fn rows_groups_and_deletion_rules() {
    let b = load(&tree());
    assert_eq!(b.availability(), Availability::Available);
    let names: Vec<_> = rows(&b).into_iter().map(|r| r.0).collect();
    assert_eq!(names, ["glfuser", "alice", "bob"]);
    // Les groupes proposés sont la liste fermée du catalogue, sans wheel.
    let offered = b.features().groups.offered();
    assert!(!offered.iter().any(|g| g.id == "wheel"));
    assert!(offered.iter().any(|g| g.id == "video"));
    // Règles de suppression : compte de la configuration, compte courant, dernier administrateur.
    assert_eq!(
        b.features().accounts.deletable("glfuser"),
        Err(Undeletable::NotManaged)
    );
    assert_eq!(
        b.features().accounts.deletable("root"),
        Err(Undeletable::NotManaged)
    );
    assert!(b.features().accounts.deletable("bob").is_ok());
}

/// application/state.rs::accounts_outside_the_configuration_are_locked
#[test]
fn accounts_outside_the_configuration_are_locked() {
    let mut b = load(&tree());
    assert_eq!(
        b.delete_account("glfuser", true),
        Err(Undeletable::NotManaged)
    );
    assert_eq!(
        b.delete_account("nobody-here", true),
        Err(Undeletable::NotManaged)
    );
    assert!(!b.has_pending_changes());
}

/// infrastructure/accounts.rs::untracked_and_undeclared_accounts_are_left_alone
#[test]
fn untracked_accounts_are_copied_as_they_are() {
    // `ghost` est déclaré dans la région sans être suivi par l'état durable : recopié tel quel.
    let customized = corpus_text("customized/glf-customizer-0.3-persistent-hostname-accounts.nix");
    let t = tree().with_file(
        CUSTOMIZED,
        customized.replace(
            "      users.users.\"bob\"",
            "      users.users.\"ghost\" = { isNormalUser = true; description = \"Ghost\"; extraGroups = [ ]; hashedPasswordFile = \"/var/lib/glf-customizer/accounts/ghost.hash\"; };\n      users.users.\"bob\"",
        ),
    );
    let mut b = load(&t);
    assert_eq!(
        b.delete_account("ghost", false),
        Err(Undeletable::NotManaged)
    );
    b.create_account("dave", "", false, secret("longenough"))
        .unwrap();
    let body = region(&b.contribution().unwrap());
    assert!(body.contains("users.users.\"ghost\""), "{body}");
}

/// infrastructure/accounts.rs::plan_creates_keeps_and_deletes
#[test]
fn the_plan_creates_keeps_and_deletes() {
    let t = tree();
    let mut b = load(&t);
    b.create_account("dave", "Dave Example", true, secret("longenough"))
        .unwrap();
    b.delete_account("bob", false).unwrap();
    let c = b.contribution().unwrap();
    let body = region(&c);
    assert!(body.contains("users.users.\"dave\""));
    assert!(body.contains("\"wheel\""), "administrateur : wheel en tête");
    assert!(body.contains("users.users.\"alice\""));
    assert!(!body.contains("users.users.\"bob\""));
    let state = state_text(&t, &c);
    assert!(state.contains("alice,dave"), "{state}");
    assert_eq!(c.actions.len(), 3);
    assert_eq!(c.secrets.len(), 1);
}

/// infrastructure/accounts.rs::plan_refuses_everything_outside_the_contract
#[test]
fn the_plan_refuses_everything_outside_the_contract() {
    let mut b = load(&tree());
    for name in [
        "root",
        "nixbld1",
        "systemd-x",
        "Alice",
        "a b",
        "../x",
        "",
        "a\"b",
        "alice",
        "glfuser",
    ] {
        let r = b.create_account(name, "", false, secret("longenough"));
        assert!(r.is_err(), "{name:?} accepté");
    }
    assert!(matches!(
        b.create_account("root", "", false, secret("longenough")),
        Err(CreateError::Name(
            NameProblem::Reserved | NameProblem::Taken
        ))
    ));
    assert!(!b.has_pending_changes());
}

/// application/state.rs::groups_no_longer_offered_are_not_sent
/// et la règle « groupes hors catalogue refusés »
#[test]
fn groups_outside_the_catalog_are_refused_at_the_source() {
    let mut b = load(&tree());
    assert!(b.set_account_group("bob", "wheel", true).is_err());
    assert!(
        b.set_account_group("bob", "docker", true).is_err(),
        "hors catalogue"
    );
    assert!(b.set_account_group("bob", "sudo", true).is_err());
    assert!(b.set_account_groups("bob", ["video", "docker"]).is_err());
    assert!(!b.has_pending_changes(), "tout ou rien");
    assert!(b.set_account_group("bob", "audio", true).is_ok());
    assert!(b.validate().is_ok());
}

/// application/state.rs::pending_creation_can_be_cancelled
#[test]
fn a_pending_creation_can_be_cancelled() {
    let mut b = load(&tree());
    b.create_account("dave", "", false, secret("longenough"))
        .unwrap();
    assert!(b.has_pending_changes());
    assert!(b.cancel_account_creation("dave"));
    assert!(!b.has_pending_changes());
    assert!(b.contribution().unwrap().is_empty());
}

/// application/state.rs::a_restart_keeps_the_personal_folder_of_a_deleted_account
#[test]
fn the_personal_folder_decision_travels_in_the_root_action() {
    let mut b = load(&tree());
    b.delete_account("bob", true).unwrap();
    let c = b.contribution().unwrap();
    assert_eq!(
        c.actions[0],
        serde_json::json!({"type": "release_accounts", "accounts": [{"name": "bob", "delete_home": true}]})
    );
    b.keep_account("bob");
    b.delete_account("bob", false).unwrap();
    let c = b.contribution().unwrap();
    assert_eq!(
        c.actions[0],
        serde_json::json!({"type": "release_accounts", "accounts": [{"name": "bob", "delete_home": false}]})
    );
}

#[test]
fn a_catalog_that_asks_for_boot_defers_the_folder_deletion() {
    let advanced = corpus_text("customizer-catalog/advanced.json").replace(
        "\"activation\": \"switch\",\n      \"description\": \"Create or delete",
        "\"activation\": \"boot\",\n      \"description\": \"Create or delete",
    );
    let t = tree().with_system_file("/etc/glf/customizer/advanced.json", advanced);
    let mut b = load(&t);
    b.delete_account("bob", true).unwrap();
    assert!(b.home_deletion_deferred());
    assert_eq!(b.contribution().unwrap().rebuild, RebuildMode::Boot);
}

// ---------- états ----------

#[test]
fn without_the_accounts_entry_the_panel_is_hidden() {
    let t = tree_with(
        Some("customized/glf-customizer-0.3-persistent-hostname-accounts.nix"),
        None,
        Some("customizer-catalog/advanced-without-accounts.json"),
    );
    let b = load(&t);
    assert!(matches!(b.availability(), Availability::Hidden(_)));
    assert!(b.contribution().unwrap().is_empty());
}

#[test]
fn a_future_state_degrades_the_panel() {
    let t = tree_with(
        Some("customized/glf-customizer-0.3-persistent-hostname-accounts.nix"),
        Some("customizer-state/v2-future-format.nix"),
        Some("customizer-catalog/advanced.json"),
    );
    let b = load(&t);
    assert!(matches!(b.availability(), Availability::Degraded(_)));
    assert!(b.contribution().is_err());
}

#[test]
fn foreign_imports_block_the_accounts_with_a_message() {
    let t = tree_with(
        Some("customized/hand-edited-outside-region-foreign-imports.nix"),
        Some("customizer-state/v1-advanced-accounts-hostname.nix"),
        Some("customizer-catalog/advanced.json"),
    );
    let mut b = load(&t);
    b.create_account("dave", "", false, secret("longenough"))
        .unwrap();
    let errors = b.validate().unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains("imports")),
        "{errors:?}"
    );
    assert!(b.contribution().is_err());
    // Le fichier de l'utilisateur est intact.
    assert_eq!(
        t.get_str(CUSTOMIZED).unwrap(),
        corpus_text("customized/hand-edited-outside-region-foreign-imports.nix")
    );
}

#[test]
fn an_unreadable_system_degrades_instead_of_listing_nobody() {
    let mut ports = glfos_panel_testkit::TestPorts::with_tree(&tree());
    let users = fake_users();
    users.fail(glfos_core::contract::PortError::Other("denied".into()));
    ports.users = std::sync::Arc::new(users);
    let mut b = glfos_panel_users::backend(&ports.ports());
    let result = b.load_job()();
    match result {
        Err(e) => b.on_load_failed(e),
        Ok(data) => b.on_loaded(data).unwrap(),
    }
    assert!(matches!(b.availability(), Availability::Degraded(_)));
    assert!(b.features().accounts.rows().is_empty());
}

// ---------- mot de passe ----------

#[test]
fn the_password_is_nowhere_but_in_the_secret() {
    let mut b = load(&tree());
    b.create_account("dave", "Dave", true, secret(PASSWORD))
        .unwrap();
    b.set_account_group("dave", "video", true).unwrap();
    let c = b.contribution().unwrap();
    let t = tree();
    let out = applied(&t, &c);
    let everything = format!(
        "{b:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        b.pending_summary(),
        b.validate(),
        c.files,
        c.actions,
        c.secrets,
        out.files(),
        b.health(),
    );
    assert!(!everything.contains(PASSWORD), "{everything}");
    // Seule l'empreinte est référencée par le fichier Nix.
    let body = region(&c);
    assert!(body.contains("hashedPasswordFile = \"/var/lib/glf-customizer/accounts/dave.hash\""));
    assert_eq!(c.secrets.len(), 1);
}

#[test]
fn password_rules_are_refused_without_echoing_the_value() {
    let mut b = load(&tree());
    for bad in [
        "short",
        "",
        &"x".repeat(300),
        "with\nnewline!!",
        "nul\0byte-long",
    ] {
        let r = b.create_account("dave", "", false, secret(bad));
        assert!(r.is_err(), "{bad:?}");
        assert!(!format!("{r:?}").contains(bad) || bad.is_empty() || bad.len() < 6);
    }
    assert!(b.features().accounts.password_problem("12345678").is_none());
    assert!(b.features().accounts.password_problem("1234567").is_some());
}

#[test]
fn a_description_cannot_break_the_nix_file() {
    let mut b = load(&tree());
    for bad in ["a:b", "x >>> y", "a\nb", "<<<"] {
        assert!(
            b.create_account("dave", bad, false, secret("longenough"))
                .is_err(),
            "{bad:?}"
        );
    }
    b.create_account("dave", "Dave \"D\" ${x}", false, secret("longenough"))
        .unwrap();
    let out = applied(&tree(), &b.contribution().unwrap());
    glfos_customized::writer::analyze(&out.get_str(CUSTOMIZED).unwrap()).unwrap();
}

// ---------- aller-retour et fusion ----------

#[test]
fn applied_accounts_are_read_back_unchanged() {
    let t = tree();
    let mut b = load(&t);
    b.create_account("dave", "Dave", false, secret("longenough"))
        .unwrap();
    b.set_account_group("alice", "lp", true).unwrap();
    let out = applied(&t, &b.contribution().unwrap());
    // dave existe maintenant dans le système.
    let mut ports = glfos_panel_testkit::TestPorts::with_tree(&out);
    let users = fake_users();
    users.add_user(glfos_panel_testkit::doubles::account("dave", 1003));
    ports.users = std::sync::Arc::new(users);
    let mut again = glfos_panel_users::backend(&ports.ports());
    let data = again.load_job()().unwrap();
    again.on_loaded(data).unwrap();
    assert!(!again.has_pending_changes());
    let names: Vec<_> = rows(&again).into_iter().map(|r| r.0).collect();
    assert!(names.contains(&"dave".to_owned()));
    assert!(again.contribution().unwrap().is_empty());
}

#[test]
fn the_hostname_and_the_other_panels_state_keys_are_kept() {
    let t = tree();
    let mut b = load(&t);
    b.create_account("dave", "", false, secret("longenough"))
        .unwrap();
    let c = b.contribution().unwrap();
    assert!(region(&c).contains("networking.hostName = lib.mkForce \"glf-laptop\";"));
    let state = state_text(&t, &c);
    assert!(state.contains("\"hostname\" = \"glf-laptop\";"));
    assert!(state.contains("\"plymouth-theme\""));
    // La région gérée (Personnalisation) n'est jamais touchée.
    let out = applied(&t, &c).get_str(CUSTOMIZED).unwrap();
    let managed = |s: &str| {
        let start = s.find("# >>> glf-customizer managed >>>")?;
        let end = s.find("# <<< glf-customizer managed <<<")?;
        Some(s[start..end].to_owned())
    };
    assert_eq!(managed(&out), managed(&t.get_str(CUSTOMIZED).unwrap()));
}

#[test]
fn discard_returns_to_the_loaded_state() {
    let mut b = load(&tree());
    b.create_account("dave", "", false, secret("longenough"))
        .unwrap();
    b.delete_account("bob", true).unwrap();
    b.discard();
    assert!(!b.has_pending_changes());
    assert!(b.contribution().unwrap().is_empty());
}

// ---------- snapshots ----------

#[test]
fn snapshot_of_the_files_written() {
    snapshot::settings().bind(|| {
        let t = tree();
        let mut b = load(&t);
        b.create_account("dave", "Dave Example", true, secret("longenough"))
            .unwrap();
        b.set_account_group("dave", "video", true).unwrap();
        b.set_account_group("bob", "audio", true).unwrap();
        let out = applied(&t, &b.contribution().unwrap());
        insta::assert_snapshot!(
            "customized-after-accounts",
            out.get_str(CUSTOMIZED).unwrap()
        );
        insta::assert_snapshot!("state-after-accounts", out.get_str(STATE).unwrap());
    });
}

/// Deux panneaux, un plan : Utilisateurs et une opération de Personnalisation
/// sur `glf-customizer-state.nix` (même `expected`) s'appliquent ensemble.
#[test]
fn two_panels_edit_the_state_file_in_one_plan() {
    use glfos_panel_api::{FileOp, KeyValue, StateSection};
    let t = tree();
    let mut b = load(&t);
    b.create_account("dave", "", false, secret("longenough"))
        .unwrap();
    let mut c = b.contribution().unwrap();
    assert!(!c.files.iter().any(|o| matches!(
        o,
        FileOp::Write { path, .. } if path.as_str() == STATE
    )));
    let (path, expected) = c
        .files
        .iter()
        .find_map(|o| match o {
            FileOp::EditKeys { path, expected, .. } => Some((path.clone(), expected.clone())),
            _ => None,
        })
        .expect("EditKeys d'Utilisateurs");
    c.files.push(FileOp::EditKeys {
        path,
        section: StateSection::Overrides,
        set: [("office.enable".to_owned(), KeyValue::Bool(true))].into(),
        remove: vec![],
        expected,
    });
    let state = applied(&t, &c).get_str(STATE).unwrap();
    assert!(
        state.contains("alice,bob,dave") || state.contains("alice,dave"),
        "{state}"
    );
    assert!(state.contains("\"office.enable\" = true;"), "{state}");
    assert!(state.contains("\"hostname\" = \"glf-laptop\";"), "{state}");
    assert!(state.contains("\"gaming.enable\" = true;"), "{state}");
}
