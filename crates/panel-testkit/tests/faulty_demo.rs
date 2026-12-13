//! Tests négatifs de la suite de contrat : une copie de test du panneau
//! `demo` ([`Faulty`]) dans laquelle on introduit un défaut à la fois. Chaque
//! vérification de la suite doit détecter au moins un défaut ; sans défaut,
//! la copie passe toute la suite.

// Fichier de test : les fonctions d'aide hors `#[test]` peuvent paniquer.
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};

use glfos_core::contract::Ports;
use glfos_core::SystemPaths;
use glfos_panel_api::secrecy::{ExposeSecret, SecretString};
use glfos_panel_api::{
    Availability, ChangeDescription, ChangeKind, Contribution, ExpectedFile, FileOp, Fingerprint,
    Issue, LoadJob, Loaded, Migration, MigrationItem, NixosPath, PanelBackend, PanelDescriptor,
    PanelError, Secret, SecretId, ValidationError,
};
use glfos_panel_demo::message::infrastructure::{demo_snapshot, Snapshot};
use glfos_panel_demo::DemoBackend;
use glfos_panel_testkit::contract::{Check, ContractSuite, Outcome};

/// Défaut introduit dans la copie de test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// Aucun : la copie se comporte comme `demo`.
    None,
    /// `backend.descriptor()` renvoie un descripteur invalide.
    BadDescriptor,
    /// Le `.nix` écrit diffère de celui dont l'empreinte est enregistrée.
    UnstableGenerator,
    /// L'empreinte enregistrée est ignorée : le `.nix` est toujours relu.
    AlwaysRegenerate,
    /// Une modification à la main du `.nix` n'est jamais détectée.
    IgnoreHandEdits,
    /// `.nix` sans JSON : le `.nix` n'est pas relu (valeurs par défaut).
    ReaderIgnoresNix,
    /// JSON sans `.nix` : le JSON est ignoré (valeurs par défaut).
    NixMissingResets,
    /// `data_version` future ramenée à la version courante.
    IgnoreFutureVersion,
    /// Un état `Degraded` est remplacé par un état vide (bogue de nix-samba, §2.5).
    DegradedToEmpty,
    /// `on_load_failed` ne fait rien : l'état précédent survit.
    LoadFailedKeepsState,
    /// Un fichier hors `managed_files` est écrit.
    ExtraManagedFile,
    /// Les opérations portent `absent` comme état attendu, même si le fichier existe.
    StaleExpected,
    /// `discard` ne fait rien.
    DiscardNoop,
    /// La sortie change à chaque appel.
    NonDeterministic,
    /// Une migration est proposée même sur un système migré.
    MigrationNotIdempotent,
    /// La migration supprime un fichier hors `legacy_files`.
    MigrationOutsideLegacy,
    /// Le secret est recopié dans une action (donc dans le plan JSON).
    LeakSecretInAction,
    /// Le secret apparaît dans le résumé des modifications.
    LeakSecretInSummary,
    /// Le secret apparaît dans le `Debug` du backend.
    LeakSecretInDebug,
    /// Le secret saisi n'est pas transmis (`Contribution::secrets` vide).
    ForgetSecret,
    /// Une action inconnue de son propre handler.
    ActionRefused,
    /// Un secret transmis sans action qui le référence.
    UnreferencedSecret,
}

static BAD_DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "Demo!",
    ..glfos_panel_demo::DESCRIPTOR
};

static NO_SETTINGS_DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    managed_files: &["demo.nix"],
    ..glfos_panel_demo::DESCRIPTOR
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Copie de test du panneau `demo`, avec un défaut.
struct Faulty {
    inner: DemoBackend,
    fault: Fault,
    paths: SystemPaths,
    pin: Option<SecretString>,
}

impl std::fmt::Debug for Faulty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let pin = match (&self.pin, self.fault) {
            (Some(pin), Fault::LeakSecretInDebug) => pin.expose_secret().to_owned(),
            (Some(_), _) => "[REDACTED]".to_owned(),
            (None, _) => "None".to_owned(),
        };
        f.debug_struct("Faulty")
            .field("inner", &self.inner)
            .field("pin", &pin)
            .finish()
    }
}

impl Faulty {
    fn new(ports: &Ports, fault: Fault) -> Self {
        Faulty {
            inner: glfos_panel_demo::backend(ports),
            fault,
            paths: ports.paths.clone(),
            pin: None,
        }
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.inner.set_enabled(enabled);
    }

    fn set_message(&mut self, message: &str) {
        self.inner.set_message(message);
    }

    fn set_marker(&mut self, marker: Option<String>) {
        self.inner.set_marker(marker);
    }

    fn set_pin(&mut self, pin: Option<SecretString>) {
        self.pin = pin.clone();
        self.inner.set_pin(pin);
    }

    fn load_empty(&mut self) {
        if let Ok(snapshot) = demo_snapshot(&self.paths) {
            let _ = self.inner.on_loaded(Loaded::new(snapshot));
        }
    }
}

/// Modifie `settings.json` lu (JSON) sans changer son état attendu.
fn edit_settings(snapshot: &mut Snapshot, edit: impl FnOnce(&mut serde_json::Value, &Snapshot)) {
    let Some(bytes) = &snapshot.settings.content else {
        return;
    };
    let Ok(mut json) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return;
    };
    edit(&mut json, snapshot);
    snapshot.settings.content = Some(serde_json::to_vec_pretty(&json).unwrap());
}

fn corrupt_snapshot(snapshot: &mut Snapshot, fault: Fault) {
    match fault {
        Fault::AlwaysRegenerate => edit_settings(snapshot, |json, _| {
            json["generated"]["demo.nix"]["sha256"] = "0".repeat(64).into();
        }),
        Fault::IgnoreHandEdits => edit_settings(snapshot, |json, snap| {
            if let Some(nix) = &snap.nix.content {
                json["generated"]["demo.nix"]["sha256"] = Fingerprint::of(nix).to_string().into();
            }
        }),
        Fault::IgnoreFutureVersion => edit_settings(snapshot, |json, _| {
            if json["data_version"].as_u64().unwrap_or(0) > 1 {
                json["data_version"] = 1.into();
            }
        }),
        Fault::ReaderIgnoresNix if snapshot.settings.content.is_none() => {
            snapshot.nix.content = None;
        }
        Fault::NixMissingResets if snapshot.nix.content.is_none() => {
            snapshot.settings.content = None;
        }
        _ => {}
    }
}

/// Migration qui ajoute une opération (défauts de migration).
struct ExtraOp {
    inner: Option<Box<dyn Migration>>,
    extra: FileOp,
}

impl Migration for ExtraOp {
    fn id(&self) -> &'static str {
        self.inner.as_ref().map_or("faulty-extra", |m| m.id())
    }
    fn source_version(&self) -> u32 {
        0
    }
    fn target_version(&self) -> u32 {
        1
    }
    fn describe(&self) -> String {
        "faulty migration".into()
    }
    fn items(&self) -> Vec<MigrationItem> {
        self.inner.as_ref().map(|m| m.items()).unwrap_or_default()
    }
    fn operations(&self, excluded: &[String]) -> Result<Vec<FileOp>, PanelError> {
        let mut ops = match &self.inner {
            Some(m) => m.operations(excluded)?,
            None => vec![],
        };
        ops.push(self.extra.clone());
        Ok(ops)
    }
}

fn path(p: &str) -> NixosPath {
    NixosPath::new(p).unwrap()
}

impl PanelBackend for Faulty {
    fn descriptor(&self) -> &'static PanelDescriptor {
        if self.fault == Fault::BadDescriptor {
            &BAD_DESCRIPTOR
        } else {
            self.inner.descriptor()
        }
    }

    fn load_job(&self) -> LoadJob {
        let job = self.inner.load_job();
        let fault = self.fault;
        Box::new(move || {
            let mut snapshot: Snapshot = job()?.downcast()?;
            corrupt_snapshot(&mut snapshot, fault);
            Ok(Loaded::new(snapshot))
        })
    }

    fn on_loaded(&mut self, loaded: Loaded) -> Result<(), PanelError> {
        self.pin = None;
        let result = self.inner.on_loaded(loaded);
        if self.fault == Fault::DegradedToEmpty
            && matches!(self.inner.availability(), Availability::Degraded(_))
        {
            self.load_empty();
        }
        result
    }

    fn on_load_failed(&mut self, error: PanelError) {
        match self.fault {
            Fault::LoadFailedKeepsState => {}
            Fault::DegradedToEmpty => self.load_empty(),
            _ => {
                self.pin = None;
                self.inner.on_load_failed(error);
            }
        }
    }

    fn availability(&self) -> Availability {
        self.inner.availability()
    }

    fn health(&self) -> Vec<Issue> {
        self.inner.health()
    }

    fn has_pending_changes(&self) -> bool {
        self.inner.has_pending_changes()
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let mut summary = self.inner.pending_summary();
        if let (Fault::LeakSecretInSummary, Some(pin)) = (self.fault, &self.pin) {
            let mut line = ChangeDescription::new(ChangeKind::Added, "PIN");
            line.detail = Some(pin.expose_secret().to_owned());
            summary.push(line);
        }
        summary
    }

    fn validate(&self) -> Result<(), Vec<ValidationError>> {
        self.inner.validate()
    }

    fn contribution(&self) -> Result<Contribution, PanelError> {
        let mut c = self.inner.contribution()?;
        let writes = !c.files.is_empty();
        match self.fault {
            Fault::UnstableGenerator | Fault::NonDeterministic => {
                let tag = if self.fault == Fault::NonDeterministic {
                    format!("# run {}\n", COUNTER.fetch_add(1, Ordering::SeqCst))
                } else {
                    "# unstable\n".to_owned()
                };
                for op in &mut c.files {
                    if let FileOp::Write { path, content, .. } = op {
                        if path.as_str().ends_with(".nix") {
                            content.push_str(&tag);
                        }
                    }
                }
            }
            Fault::ExtraManagedFile if writes => c.files.push(FileOp::Write {
                path: path("customConfig/GLF-Apps/demo/extra.nix"),
                content: "{ }\n".into(),
                expected: ExpectedFile::Absent,
            }),
            Fault::StaleExpected => {
                for op in &mut c.files {
                    if let FileOp::Write { expected, .. } = op {
                        *expected = ExpectedFile::Absent;
                    }
                }
            }
            Fault::LeakSecretInAction => {
                if let Some(pin) = &self.pin {
                    c.actions.push(serde_json::json!({
                        "type": "write_marker",
                        "text": pin.expose_secret(),
                    }));
                }
            }
            Fault::ForgetSecret => c.secrets.clear(),
            Fault::ActionRefused if !c.is_empty() => {
                c.actions
                    .push(serde_json::json!({"type": "format_disk", "device": "/dev/sda"}));
            }
            Fault::UnreferencedSecret if !c.is_empty() => c.secrets.push(Secret::new(
                SecretId::new("demo:unused").unwrap(),
                SecretString::from("unused".to_owned()),
            )),
            _ => {}
        }
        Ok(c)
    }

    fn discard(&mut self) {
        if self.fault != Fault::DiscardNoop {
            self.pin = None;
            self.inner.discard();
        }
    }

    fn migrations(&self) -> Vec<Box<dyn Migration>> {
        let inner = self.inner.migrations();
        match self.fault {
            Fault::MigrationNotIdempotent => {
                let mut out = inner;
                out.push(Box::new(ExtraOp {
                    inner: None,
                    extra: FileOp::Delete {
                        path: path("customConfig/demo.nix"),
                        expected: ExpectedFile::Absent,
                    },
                }));
                out
            }
            Fault::MigrationOutsideLegacy => inner
                .into_iter()
                .map(|m| {
                    Box::new(ExtraOp {
                        inner: Some(m),
                        extra: FileOp::Delete {
                            path: path("customConfig/other.nix"),
                            expected: ExpectedFile::Absent,
                        },
                    }) as Box<dyn Migration>
                })
                .collect(),
            _ => inner,
        }
    }
}

fn suite_for(descriptor: &'static PanelDescriptor, fault: Fault) -> ContractSuite<Faulty> {
    ContractSuite::new(descriptor, move |ports: &Ports| Faulty::new(ports, fault))
        .handler(glfos_panel_demo::privileged_handler())
        .edit(|b| {
            b.set_enabled(true);
            b.set_message(common::MESSAGE);
            b.set_marker(Some("Marker from the contract suite".into()));
        })
        .secret(|b, pin| b.set_pin(Some(pin)))
        .legacy("demo v0", common::demo_legacy_tree())
        .debug_with(|b| Some(format!("{b:?}")))
}

fn suite(fault: Fault) -> ContractSuite<Faulty> {
    suite_for(glfos_panel_demo::descriptor(), fault)
}

/// Chaque défaut et la vérification qui doit le détecter.
const DETECTIONS: &[(Fault, Check)] = &[
    (Fault::BadDescriptor, Check::Descriptor),
    (Fault::UnstableGenerator, Check::RoundTrip),
    (Fault::AlwaysRegenerate, Check::FingerprintIdentical),
    (Fault::IgnoreHandEdits, Check::FingerprintModifiedRecognized),
    (
        Fault::IgnoreHandEdits,
        Check::FingerprintModifiedUnrecognized,
    ),
    (
        Fault::DegradedToEmpty,
        Check::FingerprintModifiedUnrecognized,
    ),
    (Fault::ReaderIgnoresNix, Check::FingerprintJsonMissing),
    (Fault::NixMissingResets, Check::FingerprintNixMissing),
    (Fault::IgnoreFutureVersion, Check::FingerprintFutureVersion),
    (Fault::DegradedToEmpty, Check::FingerprintFutureVersion),
    (Fault::ExtraManagedFile, Check::ManagedFiles),
    (Fault::StaleExpected, Check::ExpectedState),
    (Fault::DiscardNoop, Check::Discard),
    (Fault::DegradedToEmpty, Check::ReadErrorDegraded),
    (Fault::LoadFailedKeepsState, Check::ReadErrorDegraded),
    (Fault::MigrationNotIdempotent, Check::MigrationsIdempotent),
    (Fault::MigrationOutsideLegacy, Check::LegacyFiles),
    (Fault::NonDeterministic, Check::Deterministic),
    (Fault::LeakSecretInAction, Check::NoSecretLeak),
    (Fault::LeakSecretInSummary, Check::NoSecretLeak),
    (Fault::LeakSecretInDebug, Check::NoSecretLeak),
    (Fault::ForgetSecret, Check::NoSecretLeak),
    (Fault::ActionRefused, Check::Actions),
    (Fault::UnreferencedSecret, Check::Actions),
];

fn assert_detects(fault: Fault, check: Check) {
    let outcome = suite(fault).check(check);
    assert!(
        outcome.is_failed(),
        "{check:?} does not detect {fault:?}: {outcome:?}"
    );
    eprintln!("{fault:?} detected by {check:?}: {outcome:?}");
}

#[test]
fn without_fault_the_copy_passes_everything() {
    let report = suite(Fault::None).run_all();
    report.assert_passed();
    assert!(report.skipped().is_empty(), "{report}");
}

#[test]
fn every_check_has_a_negative_test() {
    for check in Check::ALL {
        assert!(
            DETECTIONS.iter().any(|(_, c)| *c == check),
            "{check:?} has no negative test"
        );
    }
}

#[test]
fn bad_descriptor_is_detected() {
    assert_detects(Fault::BadDescriptor, Check::Descriptor);
    // Descripteur du registre invalide lui-même.
    let outcome = suite_for(&BAD_DESCRIPTOR, Fault::None).check(Check::Descriptor);
    assert!(outcome.is_failed(), "{outcome:?}");
    let outcome = suite_for(&NO_SETTINGS_DESCRIPTOR, Fault::None).check(Check::Descriptor);
    assert!(
        matches!(&outcome, Outcome::Failed(m) if m.contains("settings.json")),
        "{outcome:?}"
    );
}

#[test]
fn unstable_generator_breaks_the_round_trip() {
    assert_detects(Fault::UnstableGenerator, Check::RoundTrip);
}

#[test]
fn ignored_fingerprint_is_detected() {
    assert_detects(Fault::AlwaysRegenerate, Check::FingerprintIdentical);
}

#[test]
fn ignored_hand_edits_are_detected() {
    assert_detects(Fault::IgnoreHandEdits, Check::FingerprintModifiedRecognized);
    assert_detects(
        Fault::IgnoreHandEdits,
        Check::FingerprintModifiedUnrecognized,
    );
}

#[test]
fn json_missing_without_reading_the_nix_is_detected() {
    assert_detects(Fault::ReaderIgnoresNix, Check::FingerprintJsonMissing);
}

#[test]
fn nix_missing_without_regeneration_is_detected() {
    assert_detects(Fault::NixMissingResets, Check::FingerprintNixMissing);
}

#[test]
fn future_version_rewritten_is_detected() {
    assert_detects(Fault::IgnoreFutureVersion, Check::FingerprintFutureVersion);
}

#[test]
fn empty_state_instead_of_degraded_is_detected() {
    assert_detects(Fault::DegradedToEmpty, Check::ReadErrorDegraded);
    assert_detects(
        Fault::DegradedToEmpty,
        Check::FingerprintModifiedUnrecognized,
    );
    assert_detects(Fault::DegradedToEmpty, Check::FingerprintFutureVersion);
}

#[test]
fn stale_state_after_load_failure_is_detected() {
    assert_detects(Fault::LoadFailedKeepsState, Check::ReadErrorDegraded);
}

#[test]
fn unmanaged_file_is_detected() {
    assert_detects(Fault::ExtraManagedFile, Check::ManagedFiles);
}

#[test]
fn stale_expected_state_is_detected() {
    assert_detects(Fault::StaleExpected, Check::ExpectedState);
}

#[test]
fn discard_that_keeps_changes_is_detected() {
    assert_detects(Fault::DiscardNoop, Check::Discard);
}

#[test]
fn non_idempotent_migration_is_detected() {
    assert_detects(Fault::MigrationNotIdempotent, Check::MigrationsIdempotent);
}

#[test]
fn migration_outside_legacy_files_is_detected() {
    assert_detects(Fault::MigrationOutsideLegacy, Check::LegacyFiles);
}

#[test]
fn non_deterministic_output_is_detected() {
    assert_detects(Fault::NonDeterministic, Check::Deterministic);
}

#[test]
fn secret_leaks_are_detected() {
    for fault in [
        Fault::LeakSecretInAction,
        Fault::LeakSecretInSummary,
        Fault::LeakSecretInDebug,
        Fault::ForgetSecret,
    ] {
        assert_detects(fault, Check::NoSecretLeak);
    }
}

#[test]
fn bad_actions_are_detected() {
    assert_detects(Fault::ActionRefused, Check::Actions);
    assert_detects(Fault::UnreferencedSecret, Check::Actions);
}

#[test]
fn the_detection_table_is_exercised() {
    for (fault, check) in DETECTIONS {
        assert_detects(*fault, *check);
    }
}

/// Sans fixture, la suite saute ce qu'elle ne peut pas vérifier, sans échouer.
#[test]
fn without_fixtures_checks_are_skipped_not_failed() {
    let suite = ContractSuite::new(glfos_panel_demo::descriptor(), glfos_panel_demo::backend)
        .handler(glfos_panel_demo::privileged_handler());
    let report = suite.run_all();
    report.assert_passed();
    let skipped = report.skipped();
    assert!(skipped.contains(&Check::RoundTrip), "{report}");
    assert!(skipped.contains(&Check::MigrationsIdempotent), "{report}");
    assert!(!skipped.contains(&Check::Descriptor), "{report}");
    assert!(!skipped.contains(&Check::ReadErrorDegraded), "{report}");
    assert!(
        !skipped.contains(&Check::FingerprintFutureVersion),
        "{report}"
    );
}

/// Sans fixture, les défauts détectables sans données le sont quand même.
#[test]
fn without_fixtures_generic_faults_are_still_detected() {
    let bare = |fault: Fault| {
        ContractSuite::new(glfos_panel_demo::descriptor(), move |p: &Ports| {
            Faulty::new(p, fault)
        })
        .handler(glfos_panel_demo::privileged_handler())
    };
    assert!(bare(Fault::DegradedToEmpty)
        .check(Check::ReadErrorDegraded)
        .is_failed());
    assert!(bare(Fault::DegradedToEmpty)
        .check(Check::FingerprintModifiedUnrecognized)
        .is_failed());
    assert!(bare(Fault::BadDescriptor)
        .check(Check::Descriptor)
        .is_failed());
    assert!(bare(Fault::MigrationNotIdempotent)
        .check(Check::MigrationsIdempotent)
        .is_failed());
}
