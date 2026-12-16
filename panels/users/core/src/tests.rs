//! Tests internes du panneau : contrat de `PanelBackend` (§4.3), sans E/S,
//! sur le corpus de `tests/corpus/` (fichiers réels anonymisés). Le mot de
//! passe de ces tests est une valeur factice.

use super::*;
use glfos_core::SystemPaths;
use glfos_customized::writer::PERSISTENT_REGION;
use glfos_panel_api::{ExpectedFile, FileOp, KeyValue, RebuildMode, StateSection};
use secrecy::ExposeSecret;

macro_rules! corpus {
    ($path:literal) => {
        include_str!(concat!("../../../../tests/corpus/", $path))
    };
}

const ADVANCED: &str = corpus!("customizer-catalog/advanced.json");
const WITHOUT_ACCOUNTS: &str = corpus!("customizer-catalog/advanced-without-accounts.json");
const CUSTOMIZED: &str = corpus!("customized/glf-customizer-0.3-persistent-hostname-accounts.nix");
const STATE: &str = corpus!("customizer-state/v1-advanced-accounts-hostname.nix");
const FOREIGN: &str = corpus!("customized/hand-edited-outside-region-foreign-imports.nix");
const PASSWORD: &str = "SENTINEL-DO-NOT-LEAK-7f3a";

fn ports(mode: RunMode) -> Ports {
    let mut ports = Ports::unimplemented(SystemPaths::under_root("/nonexistent"));
    ports.mode = mode;
    ports
}

fn file(snapshot: &mut files::ReadFile, content: Option<&str>) {
    snapshot.content = content.map(|c| c.as_bytes().to_vec());
    snapshot.expected = ExpectedFile::from_content(snapshot.content.as_deref());
}

fn loaded_with(advanced: &str, customized: Option<&str>, state: Option<&str>) -> Backend {
    let paths = SystemPaths::under_root("/nonexistent");
    let mut snapshot = files::demo_snapshot(&paths).unwrap();
    snapshot.advanced.content = Some(advanced.as_bytes().to_vec());
    snapshot.system = crate::testing::system();
    file(&mut snapshot.customized, customized);
    file(&mut snapshot.state, state);
    let mut backend = backend(&ports(RunMode::System));
    backend.on_loaded(Loaded::new(snapshot)).unwrap();
    backend
}

fn loaded() -> Backend {
    loaded_with(ADVANCED, Some(CUSTOMIZED), Some(STATE))
}

fn secret(text: &str) -> SecretString {
    SecretString::from(text.to_owned())
}

fn region(contribution: &Contribution) -> &str {
    contribution
        .files
        .iter()
        .find_map(|op| match op {
            FileOp::EditRegion {
                region, content, ..
            } if region == PERSISTENT_REGION => Some(content.as_str()),
            _ => None,
        })
        .expect("persistent region edit")
}

#[test]
fn an_untouched_panel_asks_for_nothing() {
    let backend = loaded();
    assert_eq!(backend.availability(), Availability::Available);
    assert!(!backend.has_pending_changes());
    assert!(backend.contribution().unwrap().is_empty());
    let rows = backend.features().accounts.rows();
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["glfuser", "alice", "bob"]);
}

#[test]
fn a_new_account_goes_through_region_state_action_and_secret() {
    let mut backend = loaded();
    backend
        .create_account("dave", "Dave Example", false, secret(PASSWORD))
        .unwrap();
    backend.set_account_group("dave", "video", true).unwrap();
    let contribution = backend.contribution().unwrap();
    assert_eq!(contribution.rebuild, RebuildMode::Switch);
    let body = region(&contribution);
    assert!(body.contains("users.users.\"dave\" = { isNormalUser = true; description = \"Dave Example\"; extraGroups = [ \"video\" ]; hashedPasswordFile = \"/var/lib/glf-customizer/accounts/dave.hash\"; };"));
    // Le nom de la machine et les comptes existants sont recopiés.
    assert!(body.contains("networking.hostName = lib.mkForce \"glf-laptop\";"));
    assert!(body.contains("users.users.\"alice\""));
    let (set, remove) = contribution
        .files
        .iter()
        .find_map(|op| match op {
            FileOp::EditKeys {
                path,
                section: StateSection::Advanced,
                set,
                remove,
                ..
            } if path.as_str() == "glf-customizer-state.nix" => Some((set, remove)),
            _ => None,
        })
        .expect("state edit");
    assert_eq!(
        set.get("accounts"),
        Some(&KeyValue::Text("alice,bob,dave".into()))
    );
    // Les clés des autres panneaux ne sont ni écrites ni retirées.
    assert!(!set.contains_key("hostname") && !remove.iter().any(|k| k == "hostname"));
    assert!(!set.contains_key("plymouth-theme"));
    assert!(!contribution
        .files
        .iter()
        .any(|op| matches!(op, FileOp::Write { .. })));
    assert!(contribution
        .files
        .iter()
        .all(|op| !op.path().as_str().contains("configuration")));
    assert_eq!(
        contribution.actions,
        [serde_json::json!({"type": "prepare_account", "name": "dave", "secret": "account:dave"})]
    );
    assert_eq!(contribution.secrets.len(), 1);
    assert_eq!(contribution.secrets[0].value().expose_secret(), PASSWORD);
}

#[test]
fn the_password_is_nowhere_but_in_the_secret() {
    let mut backend = loaded();
    backend
        .create_account("dave", "Dave", true, secret(PASSWORD))
        .unwrap();
    let contribution = backend.contribution().unwrap();
    let everything = format!(
        "{backend:?} {:?} {:?} {:?} {:?} {:?}",
        backend.pending_summary(),
        backend.validate(),
        contribution.files,
        contribution.actions,
        contribution.secrets,
    );
    assert!(!everything.contains(PASSWORD), "{everything}");
}

#[test]
fn a_creation_can_be_cancelled() {
    let mut backend = loaded();
    backend
        .create_account("dave", "", false, secret("longenough"))
        .unwrap();
    assert!(backend.has_pending_changes());
    assert!(backend.cancel_account_creation("dave"));
    assert!(!backend.has_pending_changes());
    assert!(backend.contribution().unwrap().is_empty());
    assert!(backend.set_account_group("dave", "video", true).is_err());
}

#[test]
fn a_deleted_account_leaves_the_region_the_state_and_gets_root_actions() {
    let mut backend = loaded();
    backend.delete_account("bob", true).unwrap();
    let contribution = backend.contribution().unwrap();
    let body = region(&contribution);
    assert!(!body.contains("\"bob\""));
    assert!(body.contains("\"alice\""));
    assert_eq!(
        contribution.actions,
        [
            serde_json::json!({"type": "release_accounts", "accounts": [{"name": "bob", "delete_home": true}]}),
            serde_json::json!({"type": "finish_removals", "names": ["bob"]}),
        ]
    );
    assert!(contribution.secrets.is_empty());
    backend.keep_account("bob");
    assert!(backend.contribution().unwrap().is_empty());
}

#[test]
fn accounts_outside_the_configuration_are_locked_and_never_deleted() {
    let mut backend = loaded();
    // glfuser : configuration.nix (courant, jamais supprimable).
    assert_eq!(
        backend.delete_account("glfuser", true),
        Err(Undeletable::NotManaged)
    );
    assert_eq!(
        backend.delete_account("root", false),
        Err(Undeletable::NotManaged)
    );
    assert!(!backend.has_pending_changes());
    // Ses groupes restent modifiables (compte déclaré à NixOS).
    backend.set_account_group("glfuser", "audio", true).unwrap();
    let contribution = backend.contribution().unwrap();
    // `docker` n'est plus au catalogue publié : il n'est pas réécrit.
    assert!(region(&contribution).contains("users.users.\"glfuser\".extraGroups = [ \"audio\" ];"));
}

#[test]
fn groups_outside_the_closed_list_are_refused() {
    let mut backend = loaded();
    assert!(backend.set_account_group("bob", "wheel", true).is_err());
    assert!(backend.set_account_group("bob", "sudo", true).is_err());
    assert!(backend
        .set_account_groups("bob", ["video", "docker", "wheel"])
        .is_err());
    assert!(!backend.has_pending_changes());
}

#[test]
fn the_panel_is_hidden_without_the_accounts_entry() {
    let backend = loaded_with(WITHOUT_ACCOUNTS, Some(CUSTOMIZED), Some(STATE));
    assert!(matches!(backend.availability(), Availability::Hidden(_)));
    assert!(backend.contribution().unwrap().is_empty());
}

#[test]
fn a_state_from_the_future_degrades_the_panel() {
    let backend = loaded_with(
        ADVANCED,
        Some(CUSTOMIZED),
        Some(corpus!("customizer-state/v2-future-format.nix")),
    );
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(backend.contribution().is_err());
}

#[test]
fn foreign_imports_block_the_accounts_with_a_message() {
    let mut backend = loaded_with(ADVANCED, Some(FOREIGN), Some(STATE));
    backend
        .create_account("dave", "", false, secret("longenough"))
        .unwrap();
    let errors = backend.validate().unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains("imports")),
        "{errors:?}"
    );
    assert!(backend.contribution().is_err());
}

#[test]
fn a_read_failure_degrades_instead_of_emptying() {
    let mut backend = loaded();
    backend.on_load_failed(PanelError::Read {
        path: "/etc/passwd".into(),
        message: "denied".into(),
    });
    assert!(matches!(backend.availability(), Availability::Degraded(_)));
    assert!(backend.features().accounts.rows().is_empty());
}

#[test]
fn the_reboot_defers_the_deletion_of_a_folder() {
    let mut backend = loaded_with(
        &ADVANCED.replace(
            "\"activation\": \"switch\",\n      \"description\": \"Create or delete",
            "\"activation\": \"boot\",\n      \"description\": \"Create or delete",
        ),
        Some(CUSTOMIZED),
        Some(STATE),
    );
    backend.delete_account("bob", true).unwrap();
    assert!(backend.home_deletion_deferred());
    assert_eq!(backend.contribution().unwrap().rebuild, RebuildMode::Boot);
}

#[test]
fn demo_data_loads_and_discard_restores() {
    let mut backend = backend(&ports(RunMode::Demo));
    let data = backend.load_job()().unwrap();
    backend.on_loaded(data).unwrap();
    assert!(backend.is_ready());
    assert_eq!(backend.features().accounts.rows().len(), 3);
    backend
        .create_account("dave", "", false, secret("longenough"))
        .unwrap();
    backend.discard();
    assert!(!backend.has_pending_changes());
}
