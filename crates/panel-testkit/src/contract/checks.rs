//! Les vérifications de la suite de contrat (voir le tableau de `contract`).

use std::collections::BTreeSet;

use glfos_core::entity::{
    decode_helper_input, encode_helper_input, ApplyPlan, ApplyRequest, HelperCommand, PanelPlan,
    PlanLimits,
};
use glfos_core::usecase::Whitelist;
use glfos_panel_api::secrecy::{ExposeSecret, SecretString};
use glfos_panel_api::{
    Contribution, FileOp, Fingerprint, PanelBackend, PanelError, SecretStore, GLF_APPS_DIR,
};

use super::session::{load, Observation, Session};
use super::{Check, ContractSuite, CANARY_SECRET};
use crate::apply::apply_ops;
use crate::ports::TestPorts;
use crate::tree::{hand_edit, NixosTree};

/// Fin anticipée d'une vérification.
pub(super) enum Stop {
    Skip(String),
    Fail(String),
}

type Res<T = ()> = Result<T, Stop>;

fn fail<T>(message: impl Into<String>) -> Res<T> {
    Err(Stop::Fail(message.into()))
}

fn skip<T>(message: impl Into<String>) -> Res<T> {
    Err(Stop::Skip(message.into()))
}

macro_rules! ensure {
    ($cond:expr, $($arg:tt)+) => {
        if !$cond {
            return fail(format!($($arg)+));
        }
    };
}

const SETTINGS: &str = "settings.json";

/// Données de référence : l'arborescence après application de ce que le
/// panneau écrit quand on le modifie sur une installation fraîche.
struct Reference {
    /// Arborescence après application.
    tree: NixosTree,
}

/// Un état où le panneau produit (peut-être) quelque chose : nom, arborescence
/// de départ, observation après chargement (et édition éventuelle).
struct Writing {
    name: String,
    tree: NixosTree,
    obs: Observation,
}

pub(super) fn run<B: PanelBackend>(suite: &ContractSuite<B>, check: Check) -> Res {
    match check {
        Check::Descriptor => suite.descriptor_check(),
        Check::RoundTrip => suite.round_trip(),
        Check::FingerprintIdentical => suite.fingerprint_identical(),
        Check::FingerprintModifiedRecognized => suite.fingerprint_recognized(),
        Check::FingerprintModifiedUnrecognized => suite.fingerprint_unrecognized(),
        Check::FingerprintJsonMissing => suite.fingerprint_json_missing(),
        Check::FingerprintNixMissing => suite.fingerprint_nix_missing(),
        Check::FingerprintFutureVersion => suite.fingerprint_future_version(),
        Check::ManagedFiles => suite.managed_files(),
        Check::ExpectedState => suite.expected_state(),
        Check::Discard => suite.discard(),
        Check::ReadErrorDegraded => suite.read_error_degraded(),
        Check::MigrationsIdempotent => suite.migrations_idempotent(),
        Check::LegacyFiles => suite.legacy_files(),
        Check::Deterministic => suite.deterministic(),
        Check::NoSecretLeak => suite.no_secret_leak(),
        Check::Actions => suite.actions(),
    }
}

/// Résumé lisible des écarts entre deux textes (première ligne différente).
fn first_difference(a: &str, b: &str) -> String {
    for (i, (la, lb)) in a.lines().zip(b.lines()).enumerate() {
        if la != lb {
            return format!("line {}: {la:?} != {lb:?}", i + 1);
        }
    }
    format!("{} lines vs {} lines", a.lines().count(), b.lines().count())
}

fn text(bytes: Option<&[u8]>) -> String {
    bytes
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_else(|| "<absent>".into())
}

impl<B: PanelBackend> ContractSuite<B> {
    // ------------------------------------------------------------------
    // Outils
    // ------------------------------------------------------------------

    /// Chemins (relatifs à `/etc/nixos`) des fichiers gérés.
    fn managed(&self) -> Vec<String> {
        self.descriptor
            .managed_files
            .iter()
            .map(|f| format!("{}/{f}", self.descriptor.glf_apps_dir()))
            .collect()
    }

    fn settings_path(&self) -> Option<String> {
        self.descriptor
            .managed_files
            .contains(&SETTINGS)
            .then(|| format!("{}/{SETTINGS}", self.descriptor.glf_apps_dir()))
    }

    fn nix_paths(&self) -> Vec<String> {
        self.managed()
            .into_iter()
            .filter(|p| p.ends_with(".nix"))
            .collect()
    }

    /// Construit et charge un backend sur `tree` ; vérifie les invariants.
    fn session(&self, name: &str, tree: &NixosTree) -> Res<Session<B>> {
        let ports = TestPorts::with_tree(tree);
        let mut backend = (self.factory)(&ports.ports());
        load(&mut backend).map_err(|e| Stop::Fail(format!("{name}: {e}")))?;
        let session = Session { ports, backend };
        session
            .observe()
            .check_invariants()
            .map_err(|e| Stop::Fail(format!("{name}: {e}")))?;
        Ok(session)
    }

    fn observe(&self, name: &str, session: &Session<B>) -> Res<Observation> {
        let obs = session.observe();
        obs.check_invariants()
            .map_err(|e| Stop::Fail(format!("{name}: {e}")))?;
        Ok(obs)
    }

    fn apply_edit(&self, backend: &mut B) -> bool {
        match &self.edit {
            Some(edit) => {
                edit(backend);
                true
            }
            None => false,
        }
    }

    /// Applique la contribution et les migrations observées à `tree`.
    fn apply(&self, name: &str, tree: &NixosTree, obs: &Observation) -> Res<NixosTree> {
        let contribution = match &obs.contribution {
            Ok(c) => c,
            Err(e) => return fail(format!("{name}: contribution() failed: {e}")),
        };
        let mut ops = contribution.files.clone();
        ops.extend(
            obs.migration_ops()
                .map_err(|e| Stop::Fail(format!("{name}: {e}")))?,
        );
        let mut after = tree.clone();
        apply_ops(&mut after, &ops).map_err(|e| {
            Stop::Fail(format!(
                "{name}: the file operations cannot be applied: {e}"
            ))
        })?;
        Ok(after)
    }

    /// Après application, un rechargement ne doit plus rien proposer.
    fn expect_fixpoint(&self, name: &str, after: &NixosTree) -> Res {
        let session = self.session(&format!("{name}, reloaded after applying"), after)?;
        let obs = session.observe();
        ensure!(
            !obs.is_degraded(),
            "{name}: the panel is Degraded after reloading what it wrote: {:?}",
            obs.availability
        );
        ensure!(
            !obs.has_pending,
            "{name}: reloading what the panel wrote still gives pending changes: {:?}",
            obs.summary
        );
        ensure!(
            obs.migrations.is_empty() || obs.migration_ops().is_ok_and(|ops| ops.is_empty()),
            "{name}: a migration is still proposed after applying it"
        );
        Ok(())
    }

    /// Arborescence de référence (installation fraîche + édition, appliquée).
    fn reference(&self) -> Res<Reference> {
        let mut session = self.session("fresh install", &self.base)?;
        let edited = self.apply_edit(&mut session.backend);
        let obs = self.observe("fresh install, edited", &session)?;
        let writes = obs
            .contribution
            .as_ref()
            .map(|c| writes_files(&c.files))
            .unwrap_or(false);
        if !writes {
            if edited {
                return fail(format!(
                    "the edit fixture produces no file to write (contribution: {:?})",
                    obs.contribution
                ));
            }
            if self.descriptor.managed_files.is_empty() {
                return skip("the panel has no managed file");
            }
            return skip("no edit fixture: give one with ContractSuite::edit (or in the closure of contract_suite!)");
        }
        let tree = self.apply("fresh install, edited", &self.base, &obs)?;
        Ok(Reference { tree })
    }

    /// États où le panneau peut produire quelque chose.
    fn writing_scenarios(&self) -> Res<Vec<Writing>> {
        let mut out = Vec::new();
        let mut push = |name: &str, tree: NixosTree, edit: bool| -> Res {
            let mut session = self.session(name, &tree)?;
            if edit {
                self.apply_edit(&mut session.backend);
                if let Some(set) = &self.secret {
                    set(
                        &mut session.backend,
                        SecretString::from(CANARY_SECRET.to_owned()),
                    );
                }
            }
            let obs = self.observe(name, &session)?;
            out.push(Writing {
                name: name.to_owned(),
                tree,
                obs,
            });
            Ok(())
        };
        push("fresh install", self.base.clone(), false)?;
        if self.edit.is_some() || self.secret.is_some() {
            push("fresh install, edited", self.base.clone(), true)?;
        }
        if let Ok(reference) = self.reference() {
            if let Some(settings) = self.settings_path() {
                push(
                    "settings.json missing",
                    reference.tree.clone().without(&settings),
                    false,
                )?;
            }
            for nix in self.nix_paths() {
                push(
                    &format!("{nix} missing"),
                    reference.tree.clone().without(&nix),
                    false,
                )?;
                push(
                    &format!("{nix} edited by hand"),
                    reference.tree.clone().edited(&nix, hand_edit::add_comment),
                    false,
                )?;
            }
        }
        for (name, tree) in &self.legacy {
            push(&format!("legacy tree {name:?}"), tree.clone(), false)?;
        }
        Ok(out)
    }

    // ------------------------------------------------------------------
    // Vérifications
    // ------------------------------------------------------------------

    fn descriptor_check(&self) -> Res {
        let d = self.descriptor;
        d.check().map_err(Stop::Fail)?;
        ensure!(
            d.data_version >= 1,
            "data_version must be at least 1 (0 is the legacy format)"
        );
        ensure!(
            d.managed_files.is_empty() || d.managed_files.contains(&SETTINGS),
            "managed_files {:?} must include settings.json, the source of truth (§4.5)",
            d.managed_files
        );
        for legacy in d.legacy_files {
            ensure!(
                !legacy.starts_with(GLF_APPS_DIR),
                "legacy file {legacy:?} is inside {GLF_APPS_DIR}: legacy files are the old applications' files (§4.6)"
            );
        }
        let backend = (self.factory)(&TestPorts::new().ports());
        ensure!(
            backend.descriptor() == d,
            "backend.descriptor() ({:?}) differs from descriptor() ({:?})",
            backend.descriptor().id,
            d.id
        );
        if let Some(handler) = &self.handler {
            ensure!(
                handler.panel_id() == d.id,
                "privileged handler reports panel id {:?} instead of {:?}",
                handler.panel_id(),
                d.id
            );
        }
        Ok(())
    }

    fn round_trip(&self) -> Res {
        let reference = self.reference()?;
        self.expect_fixpoint("fresh install, edited", &reference.tree)?;
        // Mêmes données : refaire la même édition sur ce qui a été relu ne
        // demande de réécrire aucun fichier.
        let mut session = self.session("reloaded after the edit", &reference.tree)?;
        if self.apply_edit(&mut session.backend) {
            let obs = self.observe("reloaded, edited again", &session)?;
            if let Ok(c) = &obs.contribution {
                ensure!(
                    c.files.is_empty(),
                    "the data read back differ from the data written: applying the same edit again rewrites {:?}",
                    c.files.iter().map(|op| op.path().to_string()).collect::<Vec<_>>()
                );
            }
        }
        Ok(())
    }

    fn fingerprint_identical(&self) -> Res {
        let Some(settings) = self.settings_path() else {
            return skip("no settings.json in managed_files");
        };
        let reference = self.reference()?;
        // Format commun de settings.json (§4.5).
        let json: serde_json::Value = reference
            .tree
            .get(&settings)
            .and_then(|b| serde_json::from_slice(b).ok())
            .ok_or_else(|| Stop::Fail("settings.json written by the panel is not JSON".into()))?;
        ensure!(
            json.get("panel").and_then(|v| v.as_str()) == Some(self.descriptor.id),
            "settings.json: \"panel\" must be {:?}",
            self.descriptor.id
        );
        ensure!(
            json.get("data_version").and_then(|v| v.as_u64())
                == Some(u64::from(self.descriptor.data_version)),
            "settings.json: \"data_version\" must be {}",
            self.descriptor.data_version
        );
        ensure!(
            json.get("settings").is_some_and(|v| v.is_object()),
            "settings.json: \"settings\" must be an object with one section per feature (§4.8)"
        );
        for nix in self.nix_paths() {
            let file = nix.rsplit('/').next().unwrap_or(&nix);
            let recorded = json
                .pointer(&format!("/generated/{file}/sha256"))
                .and_then(|v| v.as_str());
            let actual = reference.tree.get(&nix).map(Fingerprint::of);
            ensure!(
                recorded.is_some() && recorded == actual.as_ref().map(Fingerprint::as_str),
                "settings.json: generated.{file}.sha256 is {recorded:?}, but {file} has sha256 {:?}",
                actual.map(|f| f.to_string())
            );
        }
        let session = self.session("files just written", &reference.tree)?;
        let obs = session.observe();
        ensure!(
            obs.availability.is_available(),
            "identical fingerprint: the panel is not Available: {:?}",
            obs.availability
        );
        ensure!(
            obs.errors().is_empty(),
            "identical fingerprint: error issues reported: {:?}",
            obs.errors()
        );
        ensure!(
            !obs.has_pending,
            "identical fingerprint: the panel wants to rewrite its files: {:?}",
            obs.summary
        );
        Ok(())
    }

    fn fingerprint_recognized(&self) -> Res {
        let nix_paths = self.nix_paths();
        if nix_paths.is_empty() {
            return skip("no .nix in managed_files");
        }
        let reference = self.reference()?;
        for nix in nix_paths {
            let name = format!("{nix} edited by hand (comment added)");
            let tree = reference.tree.clone().edited(&nix, hand_edit::add_comment);
            let session = self.session(&name, &tree)?;
            let obs = session.observe();
            ensure!(
                !obs.is_degraded(),
                "{name}: a recognized hand edit makes the panel Degraded: {:?}",
                obs.availability
            );
            ensure!(
                obs.has_pending,
                "{name}: the hand edit is not detected (fingerprint ignored): the .nix should be re-read and regenerated"
            );
            let after = self.apply(&name, &tree, &obs)?;
            let (expected, got) = (text(reference.tree.get(&nix)), text(after.get(&nix)));
            ensure!(
                expected == got,
                "{name}: the regenerated file is not the canonical one: {}",
                first_difference(&expected, &got)
            );
            self.expect_fixpoint(&name, &after)?;
        }
        Ok(())
    }

    fn fingerprint_unrecognized(&self) -> Res {
        let nix_paths = self.nix_paths();
        if nix_paths.is_empty() {
            return skip("no .nix in managed_files");
        }
        let reference = self.reference().ok();
        for nix in nix_paths {
            let mut cases = vec![(
                format!("{nix} not understood, settings.json absent"),
                self.base
                    .clone()
                    .with_file(&nix, hand_edit::UNRECOGNIZED_MODULE),
            )];
            if let Some(r) = &reference {
                cases.push((
                    format!("{nix} replaced by hand with an unknown module"),
                    r.tree.clone().edited(&nix, hand_edit::unrecognized),
                ));
            }
            for (name, tree) in cases {
                let mut session = self.session(&name, &tree)?;
                let obs = session.observe();
                ensure!(
                    obs.is_degraded(),
                    "{name}: the panel must be Degraded (nothing is overwritten), got {:?}",
                    obs.availability
                );
                self.apply_edit(&mut session.backend);
                let after = self.observe(&format!("{name}, then edited"), &session)?;
                ensure!(
                    after.contribution.is_err(),
                    "{name}: an edit on the Degraded panel produces a contribution that would overwrite the hand-written file"
                );
            }
        }
        Ok(())
    }

    fn fingerprint_json_missing(&self) -> Res {
        let Some(settings) = self.settings_path() else {
            return skip("no settings.json in managed_files");
        };
        if self.nix_paths().is_empty() {
            return skip("no .nix in managed_files");
        }
        let reference = self.reference()?;
        let name = "settings.json missing";
        let tree = reference.tree.clone().without(&settings);
        let session = self.session(name, &tree)?;
        let obs = session.observe();
        ensure!(
            !obs.is_degraded(),
            "{name}: the panel must re-read the .nix, got {:?}",
            obs.availability
        );
        ensure!(
            obs.has_pending,
            "{name}: settings.json must be recreated at the next application"
        );
        let after = self.apply(name, &tree, &obs)?;
        ensure!(
            after.get(&settings).is_some(),
            "{name}: settings.json is not recreated"
        );
        for nix in self.nix_paths() {
            let (expected, got) = (text(reference.tree.get(&nix)), text(after.get(&nix)));
            ensure!(
                expected == got,
                "{name}: the data read from {nix} differ from the data that generated it: {}",
                first_difference(&expected, &got)
            );
        }
        self.expect_fixpoint(name, &after)
    }

    fn fingerprint_nix_missing(&self) -> Res {
        if self.settings_path().is_none() {
            return skip("no settings.json in managed_files");
        }
        let nix_paths = self.nix_paths();
        if nix_paths.is_empty() {
            return skip("no .nix in managed_files");
        }
        let reference = self.reference()?;
        for nix in nix_paths {
            let name = format!("{nix} missing");
            let tree = reference.tree.clone().without(&nix);
            let session = self.session(&name, &tree)?;
            let obs = session.observe();
            ensure!(
                !obs.is_degraded(),
                "{name}: settings.json alone must be enough, got {:?}",
                obs.availability
            );
            ensure!(
                obs.has_pending,
                "{name}: the .nix must be regenerated at the next application (and say so in the summary)"
            );
            let after = self.apply(&name, &tree, &obs)?;
            for file in self.managed() {
                let (expected, got) = (text(reference.tree.get(&file)), text(after.get(&file)));
                ensure!(
                    expected == got,
                    "{name}: {file} is not regenerated identically: {}",
                    first_difference(&expected, &got)
                );
            }
            self.expect_fixpoint(&name, &after)?;
        }
        Ok(())
    }

    fn fingerprint_future_version(&self) -> Res {
        let Some(settings) = self.settings_path() else {
            return skip("no settings.json in managed_files");
        };
        let future = u64::from(self.descriptor.data_version) + 1;
        let crafted = serde_json::json!({
            "panel": self.descriptor.id,
            "data_version": future,
            "generated": {},
            "settings": {},
        });
        let mut cases = vec![
            (
                "settings.json from a future version".to_owned(),
                self.base
                    .clone()
                    .with_file(&settings, format!("{crafted:#}\n")),
            ),
            (
                "settings.json unreadable".to_owned(),
                self.base.clone().with_file(&settings, "{\n  \"panel\": "),
            ),
        ];
        if let Ok(reference) = self.reference() {
            let mut json: serde_json::Value = reference
                .tree
                .get(&settings)
                .and_then(|b| serde_json::from_slice(b).ok())
                .unwrap_or_default();
            json["data_version"] = serde_json::json!(future);
            cases.push((
                "settings.json written by the panel, version bumped".to_owned(),
                reference
                    .tree
                    .clone()
                    .with_file(&settings, format!("{json:#}\n")),
            ));
            cases.push((
                "settings.json written by the panel, truncated".to_owned(),
                reference
                    .tree
                    .clone()
                    .edited(&settings, hand_edit::truncated),
            ));
        }
        for (name, tree) in cases {
            let mut session = self.session(&name, &tree)?;
            let obs = session.observe();
            ensure!(
                obs.is_degraded(),
                "{name}: the panel must be Degraded and write nothing, got {:?}",
                obs.availability
            );
            self.apply_edit(&mut session.backend);
            let after = self.observe(&format!("{name}, then edited"), &session)?;
            ensure!(
                after.contribution.is_err(),
                "{name}: an edit produces a contribution that would rewrite a newer or unreadable settings.json"
            );
        }
        Ok(())
    }

    /// Règle de liste blanche d'une opération : celle du cœur
    /// (`glfos_core::usecase::Whitelist`, tirée du descripteur), seule source
    /// de vérité (BUG-TEST-13-003).
    fn op_allowed(&self, op: &FileOp, migration: bool) -> Result<(), String> {
        Whitelist::new(&[self.descriptor])
            .check_panel(self.descriptor.id, op)
            .map_err(|e| format!("{e}{}", if migration { " (migration)" } else { "" }))
    }

    fn managed_files(&self) -> Res {
        let managed: BTreeSet<String> = self.managed().into_iter().collect();
        let mut wrote = false;
        for w in self.writing_scenarios()? {
            let Ok(c) = &w.obs.contribution else { continue };
            for op in &c.files {
                self.op_allowed(op, false)
                    .map_err(|e| Stop::Fail(format!("{}: {e}", w.name)))?;
            }
            let written: BTreeSet<String> = c
                .files
                .iter()
                .filter(|op| matches!(op, FileOp::Write { .. }))
                .filter(|op| op.path().is_under(GLF_APPS_DIR))
                .map(|op| op.path().to_string())
                .collect();
            if !written.is_empty() {
                wrote = true;
                ensure!(
                    written == managed,
                    "{}: the panel writes {written:?}; it must write exactly its managed_files {managed:?} together (settings.json records the .nix fingerprints)",
                    w.name
                );
            }
        }
        if !wrote && !managed.is_empty() {
            return skip("no fixture makes the panel write its files");
        }
        Ok(())
    }

    fn expected_state(&self) -> Res {
        let mut applied = 0;
        for w in self.writing_scenarios()? {
            if w.obs.contribution.is_err() {
                continue;
            }
            self.apply(&w.name, &w.tree, &w.obs)?;
            applied += 1;
        }
        ensure!(applied > 0, "no scenario produces a contribution");
        Ok(())
    }

    fn discard(&self) -> Res {
        if self.edit.is_none() && self.secret.is_none() {
            return skip("no edit or secret fixture: nothing to discard");
        }
        let mut cases = vec![("fresh install".to_owned(), self.base.clone())];
        if let Ok(r) = self.reference() {
            cases.push(("files written by the panel".to_owned(), r.tree));
        }
        if let Some(settings) = self.settings_path() {
            cases.push((
                "Degraded (settings.json unreadable)".to_owned(),
                self.base.clone().with_file(&settings, "{"),
            ));
        }
        for (name, tree) in &self.legacy {
            cases.push((format!("legacy tree {name:?}"), tree.clone()));
        }
        for (name, tree) in cases {
            let mut session = self.session(&name, &tree)?;
            let loaded = session.observe();
            self.apply_edit(&mut session.backend);
            if let Some(set) = &self.secret {
                set(
                    &mut session.backend,
                    SecretString::from(CANARY_SECRET.to_owned()),
                );
            }
            session.backend.discard();
            let after = self.observe(&format!("{name}, edited then discarded"), &session)?;
            if after != loaded {
                let what = [
                    ("availability", after.availability != loaded.availability),
                    ("health", after.health != loaded.health),
                    (
                        "has_pending_changes",
                        after.has_pending != loaded.has_pending,
                    ),
                    ("pending_summary", after.summary != loaded.summary),
                    ("validate", after.validate != loaded.validate),
                    ("contribution", after.contribution != loaded.contribution),
                    ("migrations", after.migrations != loaded.migrations),
                ]
                .iter()
                .filter(|(_, differs)| *differs)
                .map(|(n, _)| *n)
                .collect::<Vec<_>>();
                return fail(format!(
                    "{name}: discard() does not return to the loaded state; differences in {what:?}"
                ));
            }
        }
        Ok(())
    }

    fn read_error_degraded(&self) -> Res {
        let mut cases = vec![("fresh install".to_owned(), self.base.clone())];
        if let Ok(r) = self.reference() {
            cases.push(("files written by the panel".to_owned(), r.tree));
        }
        for (name, tree) in &self.legacy {
            cases.push((format!("legacy tree {name:?}"), tree.clone()));
        }
        let expect_degraded = |name: &str, session: &Session<B>| -> Res {
            let obs = self.observe(name, session)?;
            ensure!(
                obs.is_degraded(),
                "{name}: a read error must make the panel Degraded (never an empty state), got {:?} with contribution {:?}",
                obs.availability,
                obs.contribution.as_ref().map(|c| c.files.len())
            );
            ensure!(
                !obs.health.is_empty(),
                "{name}: Degraded but health() reports nothing"
            );
            Ok(())
        };
        for (name, tree) in cases {
            let probe = self.session(&name, &tree)?;
            for path in probe.ports.fs.paths_read() {
                let case = format!("{name}, {} unreadable", path.display());
                let ports = TestPorts::with_tree(&tree);
                ports.fs.deny(path.clone());
                let mut backend = (self.factory)(&ports.ports());
                load(&mut backend).map_err(Stop::Fail)?;
                expect_degraded(&case, &Session { ports, backend })?;
            }
            // Échec du rechargement après un chargement réussi et une
            // modification : l'état chargé ne doit pas survivre.
            let mut session = self.session(&name, &tree)?;
            self.apply_edit(&mut session.backend);
            session.ports.fs.fail_everything("input/output error");
            load(&mut session.backend).map_err(Stop::Fail)?;
            if !session.ports.fs.paths_read().is_empty() {
                expect_degraded(&format!("{name}, reload fails"), &session)?;
            }
            // Erreur remise directement par la fenêtre (on_load_failed).
            let mut session = self.session(&name, &tree)?;
            self.apply_edit(&mut session.backend);
            session.backend.on_load_failed(PanelError::Read {
                path: session.ports.nixos("customConfig"),
                message: "permission denied".into(),
            });
            expect_degraded(&format!("{name}, on_load_failed(Read)"), &session)?;
        }
        Ok(())
    }

    fn migrations_idempotent(&self) -> Res {
        let fresh = self.session("fresh install", &self.base)?.observe();
        ensure!(
            fresh.migrations.is_empty(),
            "fresh install: {} migration(s) proposed on a system without legacy files: {:?}",
            fresh.migrations.len(),
            fresh.migrations.iter().map(|m| m.id).collect::<Vec<_>>()
        );
        if let Ok(r) = self.reference() {
            let obs = self
                .session("files written by the panel", &r.tree)?
                .observe();
            ensure!(
                obs.migrations.is_empty(),
                "files written by the panel: a migration is still proposed: {:?}",
                obs.migrations.iter().map(|m| m.id).collect::<Vec<_>>()
            );
        }
        for (name, tree) in &self.legacy {
            let name = format!("legacy tree {name:?}");
            let session = self.session(&name, tree)?;
            let obs = session.observe();
            ensure!(
                !obs.is_degraded(),
                "{name}: Degraded instead of proposing a migration: {:?}",
                obs.availability
            );
            ensure!(!obs.migrations.is_empty(), "{name}: no migration detected");
            let migrations = session.backend.migrations();
            let mut ids = BTreeSet::new();
            for m in &migrations {
                ensure!(
                    ids.insert(m.id()),
                    "{name}: duplicate migration id {}",
                    m.id()
                );
                ensure!(
                    m.source_version() < m.target_version()
                        && m.target_version() <= self.descriptor.data_version,
                    "{name}: migration {} goes from version {} to {} (data_version {})",
                    m.id(),
                    m.source_version(),
                    m.target_version(),
                    self.descriptor.data_version
                );
                let items = m.items();
                let item_ids: BTreeSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
                ensure!(
                    item_ids.len() == items.len(),
                    "{name}: migration {} has duplicate item ids",
                    m.id()
                );
                let first = m.operations(&[]);
                ensure!(
                    first.is_ok(),
                    "{name}: migration {} fails: {:?}",
                    m.id(),
                    first
                );
                ensure!(
                    m.operations(&[]) == first,
                    "{name}: migration {}: operations() is not a pure function",
                    m.id()
                );
                for item in items.iter().filter(|i| i.optional) {
                    ensure!(
                        m.operations(std::slice::from_ref(&item.id)).is_ok(),
                        "{name}: migration {}: optional item {:?} cannot be excluded",
                        m.id(),
                        item.id
                    );
                }
            }
            let after = self.apply(&name, tree, &obs)?;
            self.expect_fixpoint(&name, &after)?;
        }
        if self.legacy.is_empty() && !self.descriptor.legacy_files.is_empty() {
            return skip(format!(
                "legacy_files {:?} declared but no legacy tree fixture",
                self.descriptor.legacy_files
            ));
        }
        Ok(())
    }

    fn legacy_files(&self) -> Res {
        for w in self.writing_scenarios()? {
            for m in &w.obs.migrations {
                let ops = m.operations.as_ref().map_err(|e| {
                    Stop::Fail(format!("{}: migration {} fails: {e}", w.name, m.id))
                })?;
                for op in ops {
                    self.op_allowed(op, true)
                        .map_err(|e| Stop::Fail(format!("{}: migration {}: {e}", w.name, m.id)))?;
                }
            }
        }
        if self.legacy.is_empty() && !self.descriptor.legacy_files.is_empty() {
            return skip(format!(
                "legacy_files {:?} declared but no legacy tree fixture",
                self.descriptor.legacy_files
            ));
        }
        Ok(())
    }

    fn deterministic(&self) -> Res {
        let first = self.writing_scenarios()?;
        let second = self.writing_scenarios()?;
        for (a, b) in first.iter().zip(&second) {
            if a.obs != b.obs {
                return fail(format!(
                    "{}: two loads of the same files give different results",
                    a.name
                ));
            }
            if let (Ok(ca), Ok(cb)) = (&a.obs.contribution, &b.obs.contribution) {
                let ja = serde_json::to_string(&(&ca.files, &ca.actions)).unwrap_or_default();
                let jb = serde_json::to_string(&(&cb.files, &cb.actions)).unwrap_or_default();
                ensure!(
                    ja == jb,
                    "{}: the serialized contribution differs between two runs",
                    a.name
                );
            }
        }
        // Deux appels successifs sur le même backend.
        let mut session = self.session("fresh install", &self.base)?;
        self.apply_edit(&mut session.backend);
        let c1 = session.backend.contribution();
        let c2 = session.backend.contribution();
        ensure!(
            c1 == c2,
            "contribution() called twice gives two different results"
        );
        Ok(())
    }

    fn no_secret_leak(&self) -> Res {
        let Some(set_secret) = &self.secret else {
            // Sans fixture : au moins aucun secret produit ne fuit.
            for w in self.writing_scenarios()? {
                if let Ok(c) = &w.obs.contribution {
                    for s in &c.secrets {
                        self.assert_no_leak(&w.name, &w.obs, None, s.value().expose_secret())?;
                    }
                }
            }
            return skip("no secret fixture: give one with ContractSuite::secret");
        };
        let mut session = self.session("fresh install", &self.base)?;
        self.apply_edit(&mut session.backend);
        set_secret(
            &mut session.backend,
            SecretString::from(CANARY_SECRET.to_owned()),
        );
        let name = "fresh install, secret entered";
        let obs = self.observe(name, &session)?;
        let c = obs
            .contribution
            .as_ref()
            .map_err(|e| Stop::Fail(format!("{name}: contribution() failed: {e}")))?;
        ensure!(
            c.secrets
                .iter()
                .any(|s| s.value().expose_secret() == CANARY_SECRET),
            "{name}: the secret entered is not in Contribution::secrets (it must follow the plan on stdin, never inside it)"
        );
        let debug = self.debug.as_ref().and_then(|d| d(&session.backend));
        self.assert_no_leak(name, &obs, debug.as_deref(), CANARY_SECRET)?;
        // Plan réel : la ligne JSON du plan ne contient pas le secret, qui suit
        // sur sa propre ligne et se relit (docs/protocol/secrets.md).
        let request = plan_request(self.descriptor.id, self.descriptor.data_version, c);
        let input = encode_helper_input(&request, &c.secrets)
            .map_err(|e| Stop::Fail(format!("{name}: plan cannot be encoded: {e}")))?;
        let plan_line = input.split(|b| *b == b'\n').next().unwrap_or_default();
        ensure!(
            !String::from_utf8_lossy(plan_line).contains(CANARY_SECRET),
            "{name}: the secret appears in the plan JSON"
        );
        let (_, store) = decode_helper_input(&input, &PlanLimits::DEFAULT)
            .map_err(|e| Stop::Fail(format!("{name}: the helper input cannot be decoded: {e}")))?;
        ensure!(
            store.len() == c.secrets.len(),
            "{name}: secrets lost between the panel and the helper"
        );
        Ok(())
    }

    fn assert_no_leak(
        &self,
        name: &str,
        obs: &Observation,
        backend_debug: Option<&str>,
        secret: &str,
    ) -> Res {
        if secret.is_empty() {
            return Ok(());
        }
        let mut places: Vec<(&str, String)> = vec![
            ("Debug of availability()", format!("{:?}", obs.availability)),
            ("Debug of health()", format!("{:?}", obs.health)),
            ("Debug of pending_summary()", format!("{:?}", obs.summary)),
            ("Debug of validate()", format!("{:?}", obs.validate)),
            ("Debug of contribution()", format!("{:?}", obs.contribution)),
        ];
        if let Ok(c) = &obs.contribution {
            places.push((
                "serialized file operations",
                serde_json::to_string(&c.files).unwrap_or_default(),
            ));
            places.push((
                "serialized actions",
                serde_json::to_string(&c.actions).unwrap_or_default(),
            ));
        }
        if let Some(debug) = backend_debug {
            places.push(("Debug of the backend", debug.to_owned()));
        }
        for (place, content) in places {
            ensure!(
                !content.contains(secret),
                "{name}: the secret value appears in the {place}"
            );
        }
        Ok(())
    }

    fn actions(&self) -> Res {
        let mut scenarios = self.writing_scenarios()?;
        if let Some(set) = &self.secret {
            let mut session = self.session("fresh install", &self.base)?;
            self.apply_edit(&mut session.backend);
            set(
                &mut session.backend,
                SecretString::from(CANARY_SECRET.to_owned()),
            );
            scenarios.push(Writing {
                name: "fresh install, secret entered".into(),
                tree: self.base.clone(),
                obs: self.observe("fresh install, secret entered", &session)?,
            });
        }
        let mut seen_actions = false;
        for w in &scenarios {
            let Ok(c) = &w.obs.contribution else { continue };
            let mut ids = BTreeSet::new();
            for s in &c.secrets {
                ensure!(
                    ids.insert(s.id().as_str()),
                    "{}: secret {} given twice",
                    w.name,
                    s.id()
                );
                let referenced = c
                    .actions
                    .iter()
                    .any(|a| a.to_string().contains(&format!("\"{}\"", s.id())));
                ensure!(
                    referenced,
                    "{}: secret {} is not referenced by any action",
                    w.name,
                    s.id()
                );
            }
            if c.actions.is_empty() {
                continue;
            }
            seen_actions = true;
            let Some(handler) = &self.handler else {
                return fail(format!(
                    "{}: the panel produces root actions but has no privileged_handler()",
                    w.name
                ));
            };
            let store: SecretStore = c.secrets.iter().cloned().collect();
            for action in &c.actions {
                if let Err(refusal) = handler.parse(action, &store) {
                    return fail(format!(
                        "{}: action {action} refused by the panel's own handler: {}",
                        w.name, refusal.reason
                    ));
                }
                let needs_secret = c
                    .secrets
                    .iter()
                    .any(|s| action.to_string().contains(&format!("\"{}\"", s.id())));
                if needs_secret {
                    ensure!(
                        handler.parse(action, &SecretStore::new()).is_err(),
                        "{}: action {action} is accepted without its secret",
                        w.name
                    );
                }
            }
            let request = plan_request(self.descriptor.id, self.descriptor.data_version, c);
            request
                .check(&PlanLimits::DEFAULT)
                .map_err(|e| Stop::Fail(format!("{}: invalid plan: {e}", w.name)))?;
        }
        if !seen_actions && self.handler.is_some() {
            return skip("the panel has a privileged handler but no fixture produces root actions");
        }
        Ok(())
    }
}

/// Plan d'application qui ne contient que la contribution d'un panneau.
fn plan_request(panel: &str, data_version: u32, c: &Contribution) -> ApplyRequest {
    ApplyRequest::new(
        HelperCommand::Apply,
        ApplyPlan {
            rebuild: c.rebuild,
            wiring: vec![],
            panels: vec![PanelPlan {
                panel: panel.to_owned(),
                data_version,
                files: c.files.clone(),
                actions: c.actions.clone(),
            }],
            secrets: c.secrets.iter().map(|s| s.id().clone()).collect(),
        },
    )
}

/// Vrai si une contribution écrit au moins un fichier : toute opération sauf
/// `Delete` (`Write`, `EditRegion`, `EditKeys`, ...) compte comme écriture
/// (REQ-IMPL-15-002).
fn writes_files(ops: &[FileOp]) -> bool {
    ops.iter().any(|op| !matches!(op, FileOp::Delete { .. }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use glfos_panel_api::{ExpectedFile, KeyValue, NixosPath, StateSection};

    fn path(p: &str) -> NixosPath {
        NixosPath::new(p).unwrap()
    }

    #[test]
    fn edit_region_and_edit_keys_count_as_writes() {
        let region = FileOp::EditRegion {
            path: path("customized.nix"),
            region: "glf-customizer managed".into(),
            content: "  glf.profile = \"gaming\";\n".into(),
            expected: ExpectedFile::Absent,
        };
        let keys = FileOp::EditKeys {
            path: path("glf-customizer-state.nix"),
            section: StateSection::Advanced,
            set: [("hostname".to_owned(), KeyValue::Text("v".into()))].into(),
            remove: vec![],
            expected: ExpectedFile::Absent,
        };
        let delete = FileOp::Delete {
            path: path("old.nix"),
            expected: ExpectedFile::Absent,
        };
        assert!(writes_files(std::slice::from_ref(&keys)));
        assert!(writes_files(&[region]));
        assert!(writes_files(&[delete.clone(), keys.clone()]));
        assert!(!writes_files(&[delete]));
        assert!(!writes_files(&[]));

        // RoundTrip applique réellement ces opérations (apply_ops du testkit).
        let mut tree = NixosTree::empty();
        apply_ops(&mut tree, &[keys]).unwrap();
        assert!(tree.get("glf-customizer-state.nix").is_some());
    }
}
