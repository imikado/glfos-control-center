//! Panneau « Disques » (`disks`, groupe `system`) : métier, sans GTK.
//!
//! Ce fichier **assemble** les fonctionnalités du panneau (§4.8) et
//! implémente `PanelBackend` en leur déléguant ; il ne contient pas de
//! logique métier.
//!
//! - `inventory/` : disques et partitions, par `lsblk --json` ;
//! - `mounts/` : points de montage (seule fonctionnalité à réglages, section
//!   `mounts` de `settings.json`) ;
//! - `missing/` : montages dont la partition est absente ;
//! - `format/` : formatage GPT + ext4, **action immédiate** du helper
//!   ([`privileged`]) ;
//! - `shared/` : blocs `lsblk`, montages, programmes externes ;
//! - `files` : lecture des fichiers et de l'inventaire, dans la `LoadJob` ;
//! - `nix` : `settings.json` ↔ `disks.nix` (générateur, lecteur) ;
//! - `migration` : reprise des montages de nix-disk, dans
//!   `hardware-configuration.nix` (version 0).

pub mod files;
pub mod format;
pub mod inventory;
pub mod migration;
pub mod missing;
pub mod mounts;
pub mod nix;
pub mod privileged;
pub mod shared;

use std::path::Path;
use std::sync::Arc;

use glfos_core::contract::{Ports, RunMode};
use glfos_nix::FingerprintCheck;
use glfos_panel_api::{
    Availability, ChangeDescription, ChangeKind, Contribution, FileOp, Issue, LoadJob, Loaded,
    Migration, PanelBackend, PanelDescriptor, PanelError, PanelGroup, PrivilegedHandler,
    RebuildMode, Severity, ValidationError,
};

use files::{ReadFile, Snapshot};
use format::domain::DiskFormatter;
use format::infrastructure::{DemoFormatter, HelperFormatter};
use inventory::domain::BlockSource;
use inventory::infrastructure::{LsblkSource, StaticSource};
use migration::LegacyDisksMigration;
use missing::domain::MissingMount;
use nix::SettingsError;
use shared::{Block, MountEntry};

/// Descripteur du panneau (§4.3). Titre et mots-clés sont des msgids
/// gettext, en anglais (§8.4).
pub static DESCRIPTOR: PanelDescriptor = PanelDescriptor {
    id: "disks",
    title: "Disks",
    icon_name: "drive-harddisk-symbolic",
    group: PanelGroup::System,
    order: 400,
    keywords: &[
        "disks",
        "partitions",
        "mount",
        "format",
        "storage",
        "drive",
        "usb",
    ],
    managed_files: &[nix::SETTINGS_FILE, nix::NIX_FILE],
    legacy_files: &[files::LEGACY_FILE],
    data_version: 1,
};

/// Convention du registre : descripteur statique.
pub fn descriptor() -> &'static PanelDescriptor {
    &DESCRIPTOR
}

/// Convention du registre : type concret du backend.
pub type Backend = DisksBackend;

/// Convention du registre : construction du backend avec les ports partagés.
pub fn backend(ports: &Ports) -> Backend {
    match ports.mode {
        RunMode::Demo => DisksBackend::with_parts(
            ports.clone(),
            Arc::new(StaticSource(files::DEMO_LSBLK.to_owned())),
            Arc::new(DemoFormatter::default()),
        ),
        RunMode::System => DisksBackend::with_parts(
            ports.clone(),
            Arc::new(if ports.paths.is_sandboxed() {
                // Bac à sable : le `lsblk` (faux) de la racine simulée, jamais le réel.
                LsblkSource::with_program(
                    ports
                        .paths
                        .resolve(&Path::new(shared::programs::CURRENT_SYSTEM_BIN).join("lsblk")),
                )
            } else {
                LsblkSource::system()
            }),
            Arc::new(HelperFormatter::new(ports.executor.clone(), ports.dry_run)),
        ),
    }
}

/// Convention du registre : handler des actions root (`FormatDisk`).
pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>> {
    Some(Box::new(privileged::DisksHandler::default()))
}

/// Une fonctionnalité **à réglages**, vue par l'assemblage (§4.8) : elle a sa
/// section dans `settings.json`, du nom de son module. `inventory`,
/// `missing` et `format` n'ont pas de réglages.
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
#[derive(Debug)]
pub struct Features {
    /// Fonctionnalité `mounts`.
    pub mounts: mounts::Mounts,
    /// Fonctionnalité `inventory`.
    pub inventory: inventory::Inventory,
    /// Fonctionnalité `missing`.
    pub missing: missing::Missing,
    /// Fonctionnalité `format`.
    pub format: format::Format,
    // xtask:fields (cargo xtask new-feature ajoute les champs au-dessus)
}

impl Features {
    /// Fonctionnalités avec ce formateur de disques.
    pub fn new(formatter: Arc<dyn DiskFormatter>) -> Self {
        Features {
            mounts: mounts::Mounts::default(),
            inventory: inventory::Inventory::default(),
            missing: missing::Missing,
            format: format::Format::new(formatter),
        }
    }

    /// Fonctionnalités dont le formateur est celui de la démonstration.
    pub fn for_tests() -> Self {
        Features::new(Arc::new(DemoFormatter::default()))
    }

    /// Les fonctionnalités à réglages.
    pub fn all(&self) -> Vec<&dyn Feature> {
        vec![
            &self.mounts,
            // xtask:all (cargo xtask new-feature)
        ]
    }

    /// Les fonctionnalités à réglages, modifiables.
    pub fn all_mut(&mut self) -> Vec<&mut dyn Feature> {
        vec![
            &mut self.mounts,
            // xtask:all-mut (cargo xtask new-feature)
        ]
    }
}

#[derive(Debug)]
struct Ready {
    snapshot: Snapshot,
    /// Raison pour laquelle les fichiers doivent être réécrits même sans
    /// modification de l'utilisateur (`.nix` absent ou modifié à la main).
    regenerate: Option<String>,
    /// Remarques sans gravité (modifications à la main reprises, blocs non
    /// repris…).
    issues: Vec<Issue>,
    /// Montages de `hardware-configuration.nix` proposés à la migration.
    candidates: Vec<MountEntry>,
}

#[derive(Debug)]
enum State {
    NotLoaded,
    Ready(Box<Ready>),
    Degraded(Vec<Issue>),
}

/// Backend du panneau `disks`.
#[derive(Debug)]
pub struct DisksBackend {
    ports: Ports,
    source: Arc<dyn BlockSource>,
    state: State,
    features: Features,
}

impl std::fmt::Debug for dyn BlockSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlockSource")
    }
}

impl DisksBackend {
    /// Backend avec ses adaptateurs (tests : sources et formateurs factices).
    pub fn with_parts(
        ports: Ports,
        source: Arc<dyn BlockSource>,
        formatter: Arc<dyn DiskFormatter>,
    ) -> Self {
        DisksBackend {
            ports,
            source,
            state: State::NotLoaded,
            features: Features::new(formatter),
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

    /// Cas d'usage : monte la partition `volume_path` (`/dev/sdb1`) en
    /// `mount_point`.
    pub fn add_mount(
        &mut self,
        volume_path: &str,
        mount_point: &str,
    ) -> Result<(), ValidationError> {
        let volume: Block = self
            .features
            .inventory
            .volumes()
            .into_iter()
            .find(|v| v.path == volume_path)
            .cloned()
            .ok_or_else(|| ValidationError::new("This partition no longer exists"))?;
        self.features.mounts.add(&volume, mount_point).map(|_| ())
    }

    /// Montages configurés dont la partition est absente (§6.2).
    pub fn missing_mounts(&self) -> Vec<MissingMount> {
        self.features.missing.detect(
            self.features.mounts.items(),
            self.features.inventory.disks(),
        )
    }

    /// Cas d'usage : retire de la configuration les montages absents.
    /// Renvoie leur nombre.
    pub fn remove_missing_mounts(&mut self) -> usize {
        let points: Vec<String> = self
            .missing_mounts()
            .into_iter()
            .map(|m| m.mount_point)
            .collect();
        self.features.mounts.remove_points(&points)
    }

    /// Le panneau est chargé et sans erreur.
    pub fn is_ready(&self) -> bool {
        matches!(self.state, State::Ready(_))
    }

    fn degrade(&mut self, issues: Vec<Issue>) {
        for feature in self.features.all_mut() {
            feature.unload();
        }
        self.features.inventory.set(None);
        self.state = State::Degraded(issues);
    }

    fn files_need_writing(&self, ready: &Ready) -> bool {
        ready.regenerate.is_some()
            || !ready.candidates.is_empty()
            || self.features.all().iter().any(|f| f.has_pending_changes())
    }
}

fn issue(message: &str, file: &ReadFile, detail: String) -> Vec<Issue> {
    vec![Issue::error(message)
        .with_path(file.real_path.clone())
        .with_detail(detail)]
}

/// Ce que donne l'interprétation des fichiers lus.
struct Interpreted {
    sections: nix::Sections,
    regenerate: Option<String>,
    issues: Vec<Issue>,
    candidates: Vec<MountEntry>,
}

impl Interpreted {
    fn plain(sections: nix::Sections) -> Self {
        Interpreted {
            sections,
            regenerate: None,
            issues: vec![],
            candidates: vec![],
        }
    }
}

fn sections(mounts: &[MountEntry]) -> Result<nix::Sections, String> {
    nix::sections_of(mounts)
}

fn stored_mounts(file: &nix::SettingsFile) -> Result<Vec<MountEntry>, String> {
    match file.settings.get(mounts::SECTION) {
        None => Ok(Vec::new()),
        Some(value) => serde_json::from_value::<mounts::domain::MountsSettings>(value.clone())
            .map(|s| s.items)
            .map_err(|e| e.to_string()),
    }
}

fn sorted(mut mounts: Vec<MountEntry>) -> Vec<MountEntry> {
    mounts.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    mounts
}

/// `disks.nix` modifié à la main alors que `settings.json` existe : reprise
/// des changements reconnus (§4.5).
fn take_over(
    file: nix::SettingsFile,
    nix_file: &ReadFile,
    text: &str,
) -> Result<Interpreted, Vec<Issue>> {
    let refuse = |detail: String| {
        issue(
            "disks.nix was modified by hand and cannot be understood; nothing will be overwritten",
            nix_file,
            format!("{detail}\n\n{text}"),
        )
    };
    let read = nix::reader::read_mounts(text).map_err(refuse)?;
    let known = stored_mounts(&file).map_err(refuse)?;
    if sorted(read.clone()) == sorted(known.clone()) {
        // Seule la mise en forme a changé : l'empreinte est remise à jour.
        let mut out = Interpreted::plain(file.settings);
        out.regenerate = Some("disks.nix was reformatted and will be regenerated".into());
        return Ok(out);
    }
    // Ordre de `settings.json` conservé, ajouts à la fin.
    let mut merged: Vec<MountEntry> = known
        .iter()
        .filter_map(|k| {
            read.iter()
                .find(|r| r.mount_point == k.mount_point)
                .cloned()
        })
        .collect();
    merged.extend(
        read.iter()
            .filter(|r| !known.iter().any(|k| k.mount_point == r.mount_point))
            .cloned(),
    );
    let sections = sections(&merged).map_err(refuse)?;
    let message = "Manual changes in disks.nix were taken over";
    Ok(Interpreted {
        sections,
        regenerate: Some(message.into()),
        issues: vec![Issue::new(Severity::Info, message)
            .with_path(nix_file.real_path.clone())
            .with_detail(text.to_owned())],
        candidates: vec![],
    })
}

/// Interprète les fichiers lus (tableau des empreintes de §4.5). Prudent :
/// tout ce que le panneau ne sait pas relire le met en `Degraded`, et rien
/// n'est écrasé.
fn interpret(snapshot: &Snapshot) -> Result<Interpreted, Vec<Issue>> {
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
            match (
                file.check(nix::NIX_FILE, snapshot.nix.content.as_deref()),
                nix_text,
            ) {
                (FingerprintCheck::Unchanged, _) => Ok(Interpreted::plain(file.settings)),
                (FingerprintCheck::Missing, _) | (_, None) => {
                    let mut out = Interpreted::plain(file.settings);
                    out.regenerate = Some("disks.nix is missing and will be regenerated".into());
                    Ok(out)
                }
                (_, Some(text)) => take_over(file, &snapshot.nix, &text),
            }
        }
        (None, Some(text)) => {
            let mounts = nix::reader::read_mounts(&text).map_err(|detail| {
                issue(
                    "disks.nix exists without settings.json and cannot be understood; nothing will be overwritten",
                    &snapshot.nix,
                    format!("{detail}\n\n{text}"),
                )
            })?;
            let sections = sections(&mounts)
                .map_err(|detail| issue("disks.nix cannot be understood", &snapshot.nix, detail))?;
            let mut out = Interpreted::plain(sections);
            out.regenerate =
                Some("settings.json is missing and will be created from disks.nix".into());
            Ok(out)
        }
        (None, None) => migration_candidates(snapshot),
    }
}

/// Ni `settings.json` ni `disks.nix` : première utilisation. Les montages de
/// `hardware-configuration.nix` sont proposés à la migration.
fn migration_candidates(snapshot: &Snapshot) -> Result<Interpreted, Vec<Issue>> {
    let Some(bytes) = &snapshot.hardware.content else {
        return Ok(Interpreted::plain(nix::Sections::new()));
    };
    let text = String::from_utf8_lossy(bytes);
    let warning = |message: String| {
        Issue::new(
            Severity::Warning,
            "The mounts of hardware-configuration.nix cannot be understood; none is migrated and the file is left as it is",
        )
        .with_path(snapshot.hardware.real_path.clone())
        .with_detail(message)
    };
    let (candidates, skipped) = match nix::reader::migration_candidates(&text) {
        Ok(found) => found,
        Err(message) => {
            let mut out = Interpreted::plain(nix::Sections::new());
            out.issues.push(warning(message));
            return Ok(out);
        }
    };
    // Un montage dont deux blocs disent des choses différentes ne peut pas
    // être repris : `file_systems` les a déjà fusionnés par point de montage.
    let sections = sections(&candidates).map_err(|detail| {
        issue(
            "The mounts of hardware-configuration.nix cannot be migrated",
            &snapshot.hardware,
            detail,
        )
    })?;
    let mut out = Interpreted::plain(sections);
    for (mount_point, reason) in skipped {
        out.issues.push(
            Issue::new(
                Severity::Info,
                "A mount of hardware-configuration.nix cannot be migrated and stays where it is",
            )
            .with_path(snapshot.hardware.real_path.clone())
            .with_detail(format!("{mount_point}: {reason}")),
        );
    }
    if !candidates.is_empty() {
        out.regenerate = Some("The mounts of hardware-configuration.nix will be migrated".into());
    }
    out.candidates = candidates;
    Ok(out)
}

impl PanelBackend for DisksBackend {
    fn descriptor(&self) -> &'static PanelDescriptor {
        &DESCRIPTOR
    }

    fn load_job(&self) -> LoadJob {
        let fs = self.ports.fs.clone();
        let paths = self.ports.paths.clone();
        let mode = self.ports.mode;
        let source = self.source.clone();
        let users = self.ports.users.clone();
        Box::new(move || {
            let snapshot = match mode {
                RunMode::Demo => files::demo_snapshot(&paths)?,
                RunMode::System => {
                    files::read_snapshot(fs.as_ref(), &paths, source.as_ref(), users.as_ref())?
                }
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
            self.features.inventory.set(Some(snapshot.disks.clone()));
            self.features.format.set_owners(snapshot.owners.clone());
            self.state = State::Ready(Box::new(Ready {
                snapshot,
                regenerate: found.regenerate,
                issues: found.issues,
                candidates: found.candidates,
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
                Issue::error("The disks cannot be read")
                    .with_path(path.clone())
                    .with_detail(message.clone())
            }
            other => {
                Issue::error("The Disks panel cannot be loaded").with_detail(other.to_string())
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
        if !ready.candidates.is_empty() {
            out.push(ChangeDescription::new(
                ChangeKind::Migration,
                format!(
                    "Move {} mount(s) from hardware-configuration.nix to disks.nix",
                    ready.candidates.len()
                ),
            ));
        } else if let Some(reason) = &ready.regenerate {
            out.push(ChangeDescription::new(ChangeKind::Modified, reason.clone()));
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
        // Pendant une migration, c'est elle qui écrit `disks.nix` et
        // `settings.json` (selon les montages décochés) : les écrire ici
        // aussi serait refusé par le pipeline.
        if !ready.candidates.is_empty() {
            contribution.rebuild = RebuildMode::Switch;
        } else if self.files_need_writing(ready) {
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
            State::Ready(ready) if !ready.candidates.is_empty() => {
                vec![Box::new(LegacyDisksMigration {
                    hardware: ready.snapshot.hardware.clone(),
                    settings: ready.snapshot.settings.clone(),
                    nix: ready.snapshot.nix.clone(),
                    candidates: ready.candidates.clone(),
                    current: self.features.mounts.items().to_vec(),
                })]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests;
