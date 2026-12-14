//! Panneau « Firewall » (`firewall`, groupe `network`) : métier, sans GTK.
//!
//! Ce fichier **assemble** les fonctionnalités du panneau (§4.8) et
//! implémente `PanelBackend` en leur déléguant ; il ne contient pas de
//! logique métier.
//!
//! - `rules/`, `presets/`, `interfaces/` : les fonctionnalités (`domain/`,
//!   `infrastructure/`) ;
//! - `shared` : types communs (règle, protocole, ports) ;
//! - `files` : lecture des fichiers du panneau, dans la `LoadJob` ;
//! - `nix` : `settings.json` ↔ `firewall.nix` (générateur, lecteur) ;
//! - `migration` : reprise du `customConfig/firewall.nix` de
//!   nix-firewall-mngt (version 0).

pub mod files;
pub mod interfaces;
pub mod migration;
pub mod nix;
pub mod presets;
pub mod rules;
pub mod shared;

use glfos_core::contract::{Ports, RunMode};
use glfos_nix::FingerprintCheck;
use glfos_panel_api::{
    Availability, ChangeDescription, ChangeKind, Contribution, FileOp, Issue, LoadJob, Loaded,
    Migration, PanelBackend, PanelDescriptor, PanelError, PanelGroup, PrivilegedHandler,
    RebuildMode, Severity, ValidationError,
};

use files::{ReadFile, Snapshot};
use migration::LegacyFirewallMigration;
use nix::reader;
use nix::{Model, SettingsError};
use shared::{excerpt, printable, MAX_FILE_SIZE};

/// Descripteur du panneau (§4.3). Titre et mots-clés sont des msgids
/// gettext, en anglais (§8.4).
pub static DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "firewall",
    title: "Firewall",
    // Icône du thème Adwaita (symbolique).
    icon_name: "security-high-symbolic",
    group: PanelGroup::Network,
    order: 500,
    keywords: &["firewall", "ports", "network", "security", "rules"],
    managed_files: &[nix::SETTINGS_FILE, nix::NIX_FILE],
    legacy_files: &[files::LEGACY_FILE],
    data_version: 1,
};

/// Convention du registre : descripteur statique.
pub fn descriptor() -> &'static PanelDescriptor {
    &DESCRIPTOR
}

/// Convention du registre : type concret du backend.
pub type Backend = FirewallBackend;

/// Convention du registre : construction du backend avec les ports partagés.
pub fn backend(ports: &Ports) -> Backend {
    FirewallBackend::new(ports.clone())
}

/// Convention du registre : handler des actions root (aucune : le pare-feu
/// n'écrit que des fichiers, appliqués par le pipeline commun).
pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>> {
    None
}

/// Une fonctionnalité, vue par l'assemblage (§4.8). Chaque fonctionnalité a
/// sa section dans `settings.json`, du nom de son module.
pub trait Feature {
    /// Nom de la fonctionnalité, et de sa section dans `settings.json`.
    fn name(&self) -> &'static str;
    /// Charge la section (`None` : absente, valeurs par défaut).
    fn load(&mut self, section: Option<&serde_json::Value>) -> Result<(), String>;
    /// Oublie l'état chargé (panneau non chargé ou `Degraded`).
    fn unload(&mut self);
    /// Section à écrire, d'après l'état courant.
    fn save(&self) -> Result<serde_json::Value, String>;
    /// Des modifications attendent d'être appliquées.
    fn has_pending_changes(&self) -> bool;
    /// Résumé lisible de ces modifications.
    fn pending_summary(&self) -> Vec<ChangeDescription>;
    /// Erreurs de validation de l'état courant.
    fn validate(&self) -> Vec<ValidationError>;
    /// Revient à l'état chargé.
    fn discard(&mut self);
}

/// Les fonctionnalités du panneau, une par champ.
#[derive(Debug, Default)]
pub struct Features {
    /// Fonctionnalité `rules`.
    pub rules: rules::Rules,
    /// Fonctionnalité `presets`.
    pub presets: presets::Presets,
    /// Fonctionnalité `interfaces`.
    pub interfaces: interfaces::Interfaces,
    // xtask:fields (cargo xtask new-feature ajoute les champs au-dessus)
}

impl Features {
    /// Toutes les fonctionnalités, dans l'ordre de déclaration.
    pub fn all(&self) -> Vec<&dyn Feature> {
        vec![
            &self.rules,
            &self.presets,
            &self.interfaces,
            // xtask:all (cargo xtask new-feature)
        ]
    }

    /// Toutes les fonctionnalités, modifiables.
    pub fn all_mut(&mut self) -> Vec<&mut dyn Feature> {
        vec![
            &mut self.rules,
            &mut self.presets,
            &mut self.interfaces,
            // xtask:all-mut (cargo xtask new-feature)
        ]
    }
}

#[derive(Debug)]
struct Ready {
    snapshot: Snapshot,
    /// Raison pour laquelle les fichiers doivent être réécrits même sans
    /// modification de l'utilisateur (`.nix` absent ou modifié à la main,
    /// migration…).
    regenerate: Option<String>,
    /// Remarques sans gravité (modifications à la main reprises…).
    issues: Vec<Issue>,
    /// Reprise de l'ancien fichier de nix-firewall-mngt.
    migration: Option<LegacyFirewallMigration>,
}

#[derive(Debug)]
enum State {
    NotLoaded,
    Ready(Box<Ready>),
    Degraded(Vec<Issue>),
}

/// Backend du panneau `firewall`.
#[derive(Debug)]
pub struct FirewallBackend {
    ports: Ports,
    state: State,
    features: Features,
}

impl FirewallBackend {
    /// Backend non chargé.
    pub fn new(ports: Ports) -> Self {
        FirewallBackend {
            ports,
            state: State::NotLoaded,
            features: Features::default(),
        }
    }

    /// Fonctionnalités (lecture, pour les pages).
    pub fn features(&self) -> &Features {
        &self.features
    }

    /// Fonctionnalités (cas d'usage, pour les pages).
    pub fn features_mut(&mut self) -> &mut Features {
        &mut self.features
    }

    /// Cas d'usage : ajoute des presets du catalogue comme règles. Les
    /// presets déjà présents (mêmes protocole et ports) sont ignorés. Renvoie
    /// le nombre de règles ajoutées.
    pub fn add_presets(&mut self, ids: &[String]) -> usize {
        let catalog = presets::domain::catalog();
        let wanted: Vec<_> = ids
            .iter()
            .filter_map(|id| catalog.find(id).map(|p| (id, p.to_rule())))
            .collect();
        let added = self
            .features
            .rules
            .add_many(wanted.iter().map(|(_, rule)| rule.clone()).collect());
        for (id, _) in &wanted {
            self.features.presets.mark_applied(id);
        }
        added
    }

    fn degrade(&mut self, issues: Vec<Issue>) {
        for feature in self.features.all_mut() {
            feature.unload();
        }
        self.state = State::Degraded(issues);
    }

    fn files_need_writing(&self, ready: &Ready) -> bool {
        ready.regenerate.is_some()
            || ready.migration.is_some()
            || self.features.all().iter().any(|f| f.has_pending_changes())
    }
}

fn issue(message: &str, file: &ReadFile, detail: String) -> Vec<Issue> {
    vec![Issue::error(message)
        .with_path(file.real_path.clone())
        .with_detail(excerpt(&detail))]
}

/// Ce que donne l'interprétation des fichiers lus.
struct Interpreted {
    sections: nix::Sections,
    regenerate: Option<String>,
    issues: Vec<Issue>,
    migration: Option<LegacyFirewallMigration>,
}

impl Interpreted {
    fn plain(sections: nix::Sections) -> Self {
        Interpreted {
            sections,
            regenerate: None,
            issues: vec![],
            migration: None,
        }
    }
}

/// Noms d'interface lus dans un fichier : les mêmes règles que la saisie (le
/// nom finit non quoté dans un script shell exécuté en root).
fn check_trusted(trusted: &[String]) -> Result<(), String> {
    match trusted
        .iter()
        .find(|n| interfaces::domain::validate_name(n).is_err())
    {
        Some(bad) => Err(format!(
            "Invalid trusted interface name {}: only letters, digits and . _ - + are allowed, 15 bytes at most.",
            printable(bad)
        )),
        None => Ok(()),
    }
}

/// Refuse sans l'analyser un fichier trop gros ou contenant un octet NUL.
fn guard_files(snapshot: &Snapshot) -> Result<(), Vec<Issue>> {
    let files = [&snapshot.settings, &snapshot.nix, &snapshot.legacy];
    for file in files.into_iter().chain(snapshot.default_nix.as_ref()) {
        let Some(bytes) = file.content.as_deref() else {
            continue;
        };
        if bytes.len() > MAX_FILE_SIZE {
            return Err(issue(
                "The file is too large to be read (1 MiB at most); nothing will be overwritten",
                file,
                format!("{} bytes", bytes.len()),
            ));
        }
        if bytes.contains(&0) {
            return Err(issue(
                "The file contains a NUL byte and cannot be understood; nothing will be overwritten",
                file,
                String::new(),
            ));
        }
    }
    Ok(())
}

/// Lit un `.nix` en refusant ce qu'on ne comprend pas : `Err` avec la
/// description du problème (jamais une liste vide à la place, §4.5).
fn read_model(text: &str) -> Result<(Model, reader::Parsed), String> {
    let parsed = reader::parse(text).map_err(|e| e.to_string())?;
    if !parsed.foreign.is_empty() {
        return Err(format!(
            "Not understood: {}. Free-form settings belong in customConfig/default.nix.",
            parsed.foreign.join(", ")
        ));
    }
    check_trusted(&parsed.effective.trusted)?;
    let model = Model {
        enable: parsed.effective.enable,
        rules: reader::rebuild_rules(&parsed.effective, &parsed.names),
        trusted: parsed.effective.trusted.clone(),
    };
    Ok((model, parsed))
}

/// `.nix` modifié à la main alors que `settings.json` existe : reprise des
/// changements reconnus, les noms et les règles désactivées venant de
/// `settings.json` (§4.5).
fn take_over(
    file: nix::SettingsFile,
    nix_file: &ReadFile,
    text: &str,
) -> Result<Interpreted, Vec<Issue>> {
    let refuse = |detail: String| {
        issue(
            "firewall.nix was modified by hand and cannot be understood; nothing will be overwritten",
            nix_file,
            format!("{detail}\n\n{text}"),
        )
    };
    let parsed = reader::parse(text).map_err(|e| refuse(e.to_string()))?;
    if !parsed.foreign.is_empty() {
        return Err(refuse(format!(
            "Not understood: {}. Free-form settings belong in customConfig/default.nix.",
            parsed.foreign.join(", ")
        )));
    }
    check_trusted(&parsed.effective.trusted).map_err(refuse)?;
    let stored: rules::domain::RulesSettings = match file.settings.get(rules::SECTION) {
        Some(value) => serde_json::from_value(value.clone()).map_err(|e| refuse(e.to_string()))?,
        None => rules::domain::RulesSettings::default(),
    };
    let stored_trusted: interfaces::domain::InterfacesSettings = match file
        .settings
        .get(interfaces::SECTION)
    {
        Some(value) => serde_json::from_value(value.clone()).map_err(|e| refuse(e.to_string()))?,
        None => interfaces::domain::InterfacesSettings::default(),
    };
    let known = Model {
        enable: stored.enable,
        rules: stored.items,
        trusted: stored_trusted.trusted,
    };
    if known.effective() == parsed.effective.canonical() {
        // Seule la mise en forme a changé : rien à reprendre, l'empreinte est
        // simplement remise à jour.
        let mut out = Interpreted::plain(file.settings);
        out.regenerate = Some("firewall.nix was reformatted and will be regenerated".into());
        return Ok(out);
    }
    let mut rules = reader::rebuild_rules(&parsed.effective, &reader::names_of(&known.rules));
    for kept in known.rules.iter().filter(|r| !r.enabled) {
        if !rules.iter().any(|r| r.same_target(kept)) {
            rules.push(kept.clone());
        }
    }
    let model = Model {
        enable: parsed.effective.enable,
        rules,
        trusted: parsed.effective.trusted.clone(),
    };
    let mut sections = model.sections();
    if let Some(applied) = file.settings.get(presets::SECTION) {
        sections.insert(presets::SECTION.into(), applied.clone());
    }
    let message = "Manual changes in firewall.nix were taken over";
    Ok(Interpreted {
        sections,
        regenerate: Some(message.into()),
        issues: vec![Issue::new(Severity::Info, message)
            .with_path(nix_file.real_path.clone())
            .with_detail(excerpt(text))],
        migration: None,
    })
}

/// Interprète les fichiers lus (tableau des empreintes de §4.5). Prudent :
/// tout ce que le panneau ne sait pas relire le met en `Degraded`, et rien
/// n'est écrasé.
fn interpret(snapshot: &Snapshot) -> Result<Interpreted, Vec<Issue>> {
    guard_files(snapshot)?;
    let nix_text = snapshot
        .nix
        .content
        .as_deref()
        .map(|b| String::from_utf8_lossy(b).into_owned());
    match (&snapshot.settings.content, nix_text) {
        (Some(bytes), nix_text) => {
            let file = nix::decode_settings(bytes).map_err(|e| match e {
                SettingsError::FutureVersion(version) => issue(
                    "settings.json was written by a newer version of the Control Center; nothing will be changed",
                    &snapshot.settings,
                    format!("data_version {version} > {}", DESCRIPTOR.data_version),
                ),
                SettingsError::Unreadable(message) => {
                    issue("settings.json cannot be read", &snapshot.settings, message)
                }
            })?;
            let mut out = match (
                file.check(nix::NIX_FILE, snapshot.nix.content.as_deref()),
                nix_text,
            ) {
                (FingerprintCheck::Unchanged, _) => Interpreted::plain(file.settings),
                (FingerprintCheck::Missing, _) | (_, None) => {
                    let mut out = Interpreted::plain(file.settings);
                    out.regenerate = Some("firewall.nix is missing and will be regenerated".into());
                    out
                }
                (_, Some(text)) => take_over(file, &snapshot.nix, &text)?,
            };
            if snapshot.legacy.content.is_some() {
                out.issues.push(
                    Issue::new(
                        Severity::Warning,
                        "The old customConfig/firewall.nix is still present and is not read; remove it to avoid conflicting definitions",
                    )
                    .with_path(snapshot.legacy.real_path.clone()),
                );
            }
            Ok(out)
        }
        (None, Some(text)) => {
            let (model, _) = read_model(&text).map_err(|detail| {
                issue(
                    "firewall.nix exists without settings.json and cannot be understood; nothing will be overwritten",
                    &snapshot.nix,
                    format!("{detail}\n\n{text}"),
                )
            })?;
            let mut out = Interpreted::plain(model.sections());
            out.regenerate =
                Some("settings.json is missing and will be created from firewall.nix".into());
            Ok(out)
        }
        (None, None) => match &snapshot.legacy.content {
            Some(bytes) => {
                let text = String::from_utf8_lossy(bytes).into_owned();
                let (model, _) = read_model(&text).map_err(|detail| {
                    issue(
                        "The old firewall.nix cannot be understood; it is left in place",
                        &snapshot.legacy,
                        format!("{detail}\n\n{text}"),
                    )
                })?;
                let mut out = Interpreted::plain(model.sections());
                out.regenerate = Some("The old firewall.nix will be migrated".into());
                out.migration = LegacyFirewallMigration::detect(
                    &snapshot.legacy,
                    snapshot.default_nix.as_ref(),
                );
                Ok(out)
            }
            None => Ok(Interpreted::plain(nix::Sections::new())),
        },
    }
}

impl PanelBackend for FirewallBackend {
    fn descriptor(&self) -> &'static PanelDescriptor {
        &DESCRIPTOR
    }

    fn load_job(&self) -> LoadJob {
        let fs = self.ports.fs.clone();
        let paths = self.ports.paths.clone();
        let mode = self.ports.mode;
        Box::new(move || {
            let snapshot = match mode {
                RunMode::Demo => files::demo_snapshot(&paths)?,
                RunMode::System => files::read_snapshot(fs.as_ref(), &paths)?,
            };
            Ok(Loaded::new(snapshot))
        })
    }

    fn on_loaded(&mut self, loaded: Loaded) -> Result<(), PanelError> {
        let snapshot = loaded.downcast::<Snapshot>()?;
        let found = match interpret(&snapshot) {
            Ok(found) => found,
            Err(issues) => {
                self.degrade(issues);
                return Ok(());
            }
        };
        let mut errors = Vec::new();
        for feature in self.features.all_mut() {
            if let Err(message) = feature.load(found.sections.get(feature.name())) {
                errors.push(format!("section {:?}: {message}", feature.name()));
            }
        }
        if errors.is_empty() {
            self.state = State::Ready(Box::new(Ready {
                snapshot,
                regenerate: found.regenerate,
                issues: found.issues,
                migration: found.migration,
            }));
        } else {
            let issues = issue(
                "settings.json cannot be read",
                &snapshot.settings,
                errors.join("\n"),
            );
            self.degrade(issues);
        }
        Ok(())
    }

    fn on_load_failed(&mut self, error: PanelError) {
        let issue = match &error {
            PanelError::Read { path, message } | PanelError::Parse { path, message } => {
                Issue::error("The Firewall settings cannot be read")
                    .with_path(path.clone())
                    .with_detail(message.clone())
            }
            other => {
                Issue::error("The Firewall panel cannot be loaded").with_detail(other.to_string())
            }
        };
        self.degrade(vec![issue]);
    }

    fn availability(&self) -> Availability {
        match &self.state {
            State::NotLoaded | State::Ready(_) => Availability::Available,
            State::Degraded(issues) => Availability::Degraded(issues.clone()),
        }
    }

    fn health(&self) -> Vec<Issue> {
        match &self.state {
            State::Degraded(issues) => issues.clone(),
            State::Ready(ready) => ready.issues.clone(),
            State::NotLoaded => vec![],
        }
    }

    fn has_pending_changes(&self) -> bool {
        match &self.state {
            State::Ready(ready) => self.files_need_writing(ready),
            _ => false,
        }
    }

    fn pending_summary(&self) -> Vec<ChangeDescription> {
        let State::Ready(ready) = &self.state else {
            return vec![];
        };
        let mut out = Vec::new();
        if let Some(migration) = &ready.migration {
            out.push(ChangeDescription::new(
                ChangeKind::Migration,
                migration.describe(),
            ));
        }
        if let Some(reason) = &ready.regenerate {
            if ready.migration.is_none() {
                out.push(ChangeDescription::new(ChangeKind::Modified, reason.clone()));
            }
        }
        for feature in self.features.all() {
            out.extend(feature.pending_summary());
        }
        out
    }

    fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let errors: Vec<_> = self
            .features
            .all()
            .iter()
            .flat_map(|f| f.validate())
            .collect();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn contribution(&self) -> Result<Contribution, PanelError> {
        let ready = match &self.state {
            State::NotLoaded => return Err(PanelError::NotLoaded),
            State::Degraded(issues) => return Err(PanelError::Degraded(issues.clone())),
            State::Ready(ready) => ready,
        };
        self.validate().map_err(PanelError::Invalid)?;
        let mut contribution = Contribution::empty();
        if self.files_need_writing(ready) {
            let nix = nix::generate_nix(&self.features);
            let json = nix::encode_settings(&self.features, &nix).map_err(PanelError::Other)?;
            contribution.files = vec![
                FileOp::Write {
                    path: ready.snapshot.nix.path.clone(),
                    content: nix,
                    expected: ready.snapshot.nix.expected.clone(),
                },
                FileOp::Write {
                    path: ready.snapshot.settings.path.clone(),
                    content: json,
                    expected: ready.snapshot.settings.expected.clone(),
                },
            ];
            contribution.rebuild = RebuildMode::Switch;
        }
        Ok(contribution)
    }

    fn discard(&mut self) {
        for feature in self.features.all_mut() {
            feature.discard();
        }
    }

    fn migrations(&self) -> Vec<Box<dyn Migration>> {
        match &self.state {
            State::Ready(ready) => ready
                .migration
                .clone()
                .map(|m| Box::new(m) as Box<dyn Migration>)
                .into_iter()
                .collect(),
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests;
