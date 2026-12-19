//! Branchement de `customConfig/GLF-Apps/` (spec §4.6, §5.8) : lecture de
//! l'état, `check_wiring` au lancement, opérations du socle ajoutées au plan.
//!
//! - `customConfig/GLF-Apps/default.nix` est **régénéré à chaque application**
//!   depuis le registre : il importe les modules `.nix` déclarés dans
//!   `managed_files` par les panneaux compilés, dans l'ordre des
//!   identifiants. Seuls les modules **présents après l'application** y
//!   figurent : un panneau qui n'a encore rien écrit n'y apparaît pas, ce qui
//!   évite d'importer un fichier absent (la reconstruction échouerait).
//! - `customConfig/default.nix` doit importer `./GLF-Apps` : la ligne est
//!   ajoutée dans le même plan, de façon idempotente, si un panneau écrit
//!   dans `GLF-Apps/`. Si l'ajout automatique est impossible, ces panneaux
//!   sont bloqués et la ligne à ajouter à la main est affichée.

use std::collections::BTreeSet;
use std::path::Path;

use glfos_panel_api::{ExpectedFile, FileOp, Issue, NixosPath, PanelDescriptor, GLF_APPS_DIR};

use super::editor::NixEditor;
use super::whitelist::{
    CONFIGURATION_NIX, CUSTOM_CONFIG_DEFAULT, CUSTOM_CONFIG_IMPORT, GLF_APPS_IMPORT, GLF_APPS_INDEX,
};
use crate::contract::{FileKind, FileSystem, PortError};
use crate::entity::SystemPaths;

/// Ligne à ajouter à la main dans `customConfig/default.nix` quand l'ajout
/// automatique est impossible (§4.6).
pub const MANUAL_IMPORT_LINE: &str = "imports = [ ./GLF-Apps ];";

/// Un fichier de `/etc/nixos` tel qu'il a été lu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFile {
    /// Chemin relatif à `/etc/nixos`.
    pub path: NixosPath,
    /// Contenu (`None` : absent).
    pub content: Option<Vec<u8>>,
    /// État attendu, à reporter dans les opérations (§5.8).
    pub expected: ExpectedFile,
}

impl ReadFile {
    /// Fichier lu avec ce contenu.
    pub fn new(path: NixosPath, content: Option<Vec<u8>>) -> Self {
        let expected = ExpectedFile::from_content(content.as_deref());
        ReadFile {
            path,
            content,
            expected,
        }
    }

    /// Contenu en texte (`None` si absent ou non UTF-8).
    pub fn text(&self) -> Option<&str> {
        self.content
            .as_deref()
            .and_then(|c| std::str::from_utf8(c).ok())
    }
}

/// État du branchement, lu par [`read_wiring`] (hors du thread GTK).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WiringState {
    /// `customConfig/GLF-Apps/default.nix`.
    pub index: ReadFile,
    /// `customConfig/default.nix`.
    pub custom_default: ReadFile,
    /// `configuration.nix`.
    pub configuration: ReadFile,
    /// Modules `.nix` gérés présents sur le disque.
    pub existing_modules: BTreeSet<NixosPath>,
}

/// Modules `.nix` gérés de tous les panneaux (chemins relatifs à `/etc/nixos`),
/// triés par identifiant de panneau puis dans l'ordre de `managed_files`.
pub fn managed_modules(descriptors: &[&'static PanelDescriptor]) -> Vec<NixosPath> {
    let mut sorted: Vec<&PanelDescriptor> = descriptors.to_vec();
    sorted.sort_by_key(|d| d.id);
    sorted
        .into_iter()
        .flat_map(|d| d.managed_paths().unwrap_or_default())
        .filter(|p| p.as_str().ends_with(".nix"))
        .collect()
}

/// Imports de `GLF-Apps/default.nix` (relatifs à `GLF-Apps/`, ex.
/// `./firewall/firewall.nix`) pour les modules qui existent.
pub fn index_modules(
    descriptors: &[&'static PanelDescriptor],
    exists: impl Fn(&NixosPath) -> bool,
) -> Vec<String> {
    let prefix = format!("{GLF_APPS_DIR}/");
    managed_modules(descriptors)
        .into_iter()
        .filter(|p| exists(p))
        .filter_map(|p| p.as_str().strip_prefix(&prefix).map(|m| format!("./{m}")))
        .collect()
}

fn nixos_path(path: &str) -> Result<NixosPath, PortError> {
    NixosPath::new(path).map_err(|e| PortError::Other(e.to_string()))
}

/// Lit l'état du branchement. Une erreur de lecture est une erreur, jamais
/// un fichier « absent » (§4.3).
pub fn read_wiring(
    fs: &dyn FileSystem,
    paths: &SystemPaths,
    descriptors: &[&'static PanelDescriptor],
) -> Result<WiringState, PortError> {
    let read = |path: &str| -> Result<ReadFile, PortError> {
        let path = nixos_path(path)?;
        let content = fs.read(&paths.nixos_file(&path))?;
        Ok(ReadFile::new(path, content))
    };
    let mut existing_modules = BTreeSet::new();
    for module in managed_modules(descriptors) {
        if fs.metadata(&paths.nixos_file(&module))?.is_some() {
            existing_modules.insert(module);
        }
    }
    Ok(WiringState {
        index: read(GLF_APPS_INDEX)?,
        custom_default: read(CUSTOM_CONFIG_DEFAULT)?,
        configuration: read(CONFIGURATION_NIX)?,
        existing_modules,
    })
}

/// Le branchement ne peut pas être fait automatiquement.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WiringError {
    /// `./GLF-Apps` doit être ajouté à la main dans `customConfig/default.nix`
    /// ([`MANUAL_IMPORT_LINE`]) : les panneaux qui écrivent dans `GLF-Apps/`
    /// sont bloqués (§4.6).
    #[error("./GLF-Apps must be imported by hand in customConfig/default.nix: {0}")]
    ManualImport(String),
    /// `GLF-Apps/default.nix` ne peut pas être généré (bogue d'un descripteur).
    #[error("cannot generate customConfig/GLF-Apps/default.nix: {0}")]
    Index(String),
}

/// État de l'import `./GLF-Apps` dans `customConfig/default.nix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportStatus {
    /// Présent.
    Present,
    /// Absent, ajouté automatiquement dans le prochain plan (avec l'accord de
    /// l'utilisateur, au résumé).
    Missing,
    /// Absent, à ajouter à la main ([`MANUAL_IMPORT_LINE`]) : raison en anglais.
    Manual(String),
}

/// Vérifie l'import `./GLF-Apps` sans rien modifier.
pub fn glf_apps_import_status(state: &WiringState, editor: &dyn NixEditor) -> ImportStatus {
    let Some(source) = state.custom_default.text() else {
        return ImportStatus::Manual(if state.custom_default.content.is_none() {
            "customConfig/default.nix is missing".into()
        } else {
            "customConfig/default.nix is not valid UTF-8".into()
        });
    };
    match editor.has_import(source, GLF_APPS_IMPORT) {
        Ok(true) => ImportStatus::Present,
        Ok(false) => match editor.add_import(source, GLF_APPS_IMPORT) {
            Ok(_) => ImportStatus::Missing,
            Err(e) => ImportStatus::Manual(e),
        },
        Err(e) => ImportStatus::Manual(e),
    }
}

/// Opérations du socle à ajouter au plan : `GLF-Apps/default.nix` régénéré
/// s'il change, import `./GLF-Apps` s'il manque. Rien si aucune opération
/// des panneaux ne touche `GLF-Apps/`.
pub fn wiring_ops<'a>(
    state: &WiringState,
    descriptors: &[&'static PanelDescriptor],
    panel_ops: impl IntoIterator<Item = &'a FileOp>,
    editor: &dyn NixEditor,
) -> Result<Vec<FileOp>, WiringError> {
    let mut exists = state.existing_modules.clone();
    let mut touches_glf_apps = false;
    for op in panel_ops {
        if !op.path().is_under(GLF_APPS_DIR) {
            continue;
        }
        touches_glf_apps = true;
        match op {
            FileOp::Write { path, .. } => {
                exists.insert(path.clone());
            }
            FileOp::Delete { path, .. } => {
                exists.remove(path);
            }
            _ => {}
        }
    }
    if !touches_glf_apps {
        return Ok(Vec::new());
    }

    let mut ops = Vec::new();
    let modules = index_modules(descriptors, |p| exists.contains(p));
    let index = editor.render_index(&modules).map_err(WiringError::Index)?;
    if state.index.content.as_deref() != Some(index.as_bytes()) {
        ops.push(FileOp::Write {
            path: state.index.path.clone(),
            content: index,
            expected: state.index.expected.clone(),
        });
    }
    match glf_apps_import_status(state, editor) {
        ImportStatus::Present => {}
        ImportStatus::Missing => ops.push(FileOp::AddImport {
            path: state.custom_default.path.clone(),
            import: GLF_APPS_IMPORT.to_owned(),
            expected: state.custom_default.expected.clone(),
        }),
        ImportStatus::Manual(reason) => return Err(WiringError::ManualImport(reason)),
    }
    Ok(ops)
}

/// Résultat de `check_wiring` (§4.6, §5.8), affiché au lancement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WiringReport {
    /// Import `./GLF-Apps` dans `customConfig/default.nix`.
    pub glf_apps_import: ImportStatus,
    /// `configuration.nix` importe `./customConfig` (`None` : structure non
    /// reconnue, simple avertissement).
    pub custom_config_imported: Option<bool>,
    /// Problèmes d'élévation de privilèges (helper introuvable, `pkexec` non
    /// setuid…) : s'il y en a, les panneaux passent en lecture seule.
    pub privileges: Vec<Issue>,
}

impl WiringReport {
    /// Vrai si l'application est impossible (privilèges) : panneaux en
    /// lecture seule avec explication, au lieu d'un échec au moment
    /// d'appliquer (§5.8).
    pub fn apply_blocked(&self) -> bool {
        !self.privileges.is_empty()
    }

    /// Vrai si les panneaux qui écrivent dans `GLF-Apps/` sont bloqués.
    pub fn glf_apps_blocked(&self) -> bool {
        matches!(self.glf_apps_import, ImportStatus::Manual(_))
    }

    /// Problèmes à afficher (messages en anglais, msgids à traduire par
    /// l'interface).
    pub fn issues(&self) -> Vec<Issue> {
        let mut out = self.privileges.clone();
        match &self.glf_apps_import {
            ImportStatus::Present => {}
            ImportStatus::Missing => out.push(Issue::warning(
                "The import of ./GLF-Apps is missing from customConfig/default.nix; it will be added at the next apply",
            )),
            ImportStatus::Manual(reason) => out.push(
                Issue::error(format!(
                    "Add this line to customConfig/default.nix: {MANUAL_IMPORT_LINE}"
                ))
                .with_detail(reason.clone()),
            ),
        }
        if self.custom_config_imported == Some(false) {
            out.push(Issue::warning(
                "configuration.nix does not import ./customConfig: the settings of the Control Center are not used",
            ));
        }
        out
    }
}

/// Contrôle du socle au lancement et à chaque application (§4.6, §5.8) :
/// branchement de `GLF-Apps/`, import de `./customConfig`, helper et `pkexec`.
pub fn check_wiring(
    state: &WiringState,
    editor: &dyn NixEditor,
    fs: &dyn FileSystem,
    paths: &SystemPaths,
) -> WiringReport {
    let custom_config_imported = state
        .configuration
        .text()
        .and_then(|src| editor.has_import(src, CUSTOM_CONFIG_IMPORT).ok());
    WiringReport {
        glf_apps_import: glf_apps_import_status(state, editor),
        custom_config_imported,
        privileges: check_privileges(fs, paths),
    }
}

/// Fichier dont `check_privileges` vérifie la présence et les droits.
#[derive(Clone, Copy)]
enum Target {
    Pkexec,
    Helper,
}

/// Défaut constaté sur un fichier privilégié.
#[derive(Clone, Copy)]
enum Defect {
    NotExecutable,
    NotSetuidRoot,
    NotRegularFile,
    Missing,
    CannotBeChecked,
}

/// Phrases complètes (une par cas) : chacune est un msgid traduisible, listé
/// dans `crates/app/src/domain_messages.rs` (BUG-INTEG-00-011).
const fn privilege_message(target: Target, defect: Defect) -> &'static str {
    match (target, defect) {
        (Target::Pkexec, Defect::NotExecutable) => "pkexec is not executable",
        (Target::Pkexec, Defect::NotSetuidRoot) => "pkexec is not setuid root",
        (Target::Pkexec, Defect::NotRegularFile) => "pkexec is not a regular file",
        (Target::Pkexec, Defect::Missing) => "pkexec is missing",
        (Target::Pkexec, Defect::CannotBeChecked) => "pkexec cannot be checked",
        (Target::Helper, Defect::NotExecutable) => "The privileged helper is not executable",
        (Target::Helper, Defect::NotSetuidRoot) => "The privileged helper is not setuid root",
        (Target::Helper, Defect::NotRegularFile) => "The privileged helper is not a regular file",
        (Target::Helper, Defect::Missing) => "The privileged helper is missing",
        (Target::Helper, Defect::CannotBeChecked) => "The privileged helper cannot be checked",
    }
}

/// Tous les messages de `check_privileges`, pour l'extraction et les tests.
pub fn privilege_messages() -> Vec<&'static str> {
    let mut out = Vec::new();
    for target in [Target::Pkexec, Target::Helper] {
        for defect in [
            Defect::NotExecutable,
            Defect::NotSetuidRoot,
            Defect::NotRegularFile,
            Defect::Missing,
            Defect::CannotBeChecked,
        ] {
            out.push(privilege_message(target, defect));
        }
    }
    out
}

/// `pkexec` setuid root, helper exécutable (§5.8, dernière ligne du tableau
/// « Pannes pendant l'application »).
pub fn check_privileges(fs: &dyn FileSystem, paths: &SystemPaths) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut check = |path: &Path, target: Target, setuid: bool| {
        let report = |defect: Defect| {
            Issue::error(privilege_message(target, defect)).with_path(path.to_owned())
        };
        match fs.metadata(path) {
            Ok(Some(info)) if info.kind == FileKind::File => {
                if info.mode & 0o111 == 0 {
                    issues.push(report(Defect::NotExecutable));
                } else if setuid && (info.uid != 0 || info.mode & 0o4000 == 0) {
                    issues.push(report(Defect::NotSetuidRoot));
                }
            }
            Ok(Some(_)) => issues.push(report(Defect::NotRegularFile)),
            Ok(None) => issues.push(report(Defect::Missing)),
            Err(e) => issues.push(report(Defect::CannotBeChecked).with_detail(e.to_string())),
        }
    };
    // En bac à sable (faux pkexec des tests), pas d'exigence de setuid.
    check(&paths.pkexec, Target::Pkexec, !paths.is_sandboxed());
    check(&paths.helper, Target::Helper, false);
    issues
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use glfos_panel_api::PanelGroup;

    /// Éditeur Nix de test, purement textuel (le vrai est au-dessus de
    /// `glfos-nix`). Imports reconnus sous la forme `imports = [ … ];` sur une
    /// ligne ; `mkMerge` refusé.
    pub(crate) struct TextEditor;

    impl NixEditor for TextEditor {
        fn render_index(&self, modules: &[String]) -> Result<String, String> {
            Ok(format!(
                "# glfos-control-center: panel=glf-apps version=1\n{{ ... }}:\n{{\n  imports = [ {} ];\n}}\n",
                modules.join(" ")
            ))
        }
        fn has_import(&self, source: &str, import: &str) -> Result<bool, String> {
            if source.contains("mkMerge") {
                return Err("body is lib.mkMerge".into());
            }
            Ok(source
                .lines()
                .any(|l| l.contains("imports") && l.split_whitespace().any(|w| w == import)))
        }
        fn add_import(&self, source: &str, import: &str) -> Result<String, String> {
            if self.has_import(source, import)? {
                return Ok(source.to_owned());
            }
            let at = source.find("{\n").ok_or("no attrset")? + 2;
            Ok(format!(
                "{}  imports = [ {import} ];\n{}",
                &source[..at],
                &source[at..]
            ))
        }
        fn remove_import(&self, source: &str, import: &str) -> Result<String, String> {
            Ok(source.replace(&format!(" {import}"), ""))
        }
        fn replace_region(&self, source: &str, region: &str, body: &str) -> Result<String, String> {
            let begin = format!("# >>> {region} >>>\n");
            let end = format!("# <<< {region} <<<");
            let start = source.find(&begin).ok_or("region not found")? + begin.len();
            let stop = source.find(&end).ok_or("region not found")?;
            Ok(format!("{}{body}{}", &source[..start], &source[stop..]))
        }
        fn remove_block(&self, source: &str, block: &str) -> Result<String, String> {
            let line = source
                .lines()
                .find(|l| l.trim_start().starts_with(block))
                .ok_or("block not found")?;
            Ok(source.replace(&format!("{line}\n"), ""))
        }
        fn flake_configuration(&self, _: &str) -> String {
            "GLF-OS".into()
        }
        fn flake_schema_supported(&self, flake: &str) -> bool {
            flake.starts_with("# GLF-FLAKE-SCHEMA: 2")
        }
    }

    static A: PanelDescriptor = PanelDescriptor {
        id: "alpha",
        title: "A",
        icon_name: "x",
        group: PanelGroup::System,
        order: 1,
        keywords: &[],
        managed_files: &["settings.json", "alpha.nix", "extra.nix"],
        legacy_files: &[],
        data_version: 1,
    };
    static B: PanelDescriptor = PanelDescriptor {
        id: "beta",
        title: "B",
        icon_name: "x",
        group: PanelGroup::System,
        order: 1,
        keywords: &[],
        managed_files: &["beta.nix"],
        legacy_files: &[],
        data_version: 1,
    };

    fn p(s: &str) -> NixosPath {
        NixosPath::new(s).unwrap()
    }

    pub(crate) const INSTALLER: &str = "{ lib, ... }:\n{\n  environment.systemPackages = [ ];\n}\n";

    fn state(custom_default: Option<&str>) -> WiringState {
        WiringState {
            index: ReadFile::new(p(GLF_APPS_INDEX), None),
            custom_default: ReadFile::new(
                p(CUSTOM_CONFIG_DEFAULT),
                custom_default.map(|s| s.as_bytes().to_vec()),
            ),
            configuration: ReadFile::new(
                p(CONFIGURATION_NIX),
                Some(
                    b"{\n  imports = [ ./hardware-configuration.nix ./customConfig ];\n}\n"
                        .to_vec(),
                ),
            ),
            existing_modules: BTreeSet::new(),
        }
    }

    fn write(path: &str) -> FileOp {
        FileOp::Write {
            path: p(path),
            content: "{ }\n".into(),
            expected: ExpectedFile::Absent,
        }
    }

    #[test]
    fn index_lists_existing_modules_sorted_by_panel() {
        let all = [&B, &A];
        assert_eq!(
            managed_modules(&all)
                .iter()
                .map(NixosPath::as_str)
                .collect::<Vec<_>>(),
            [
                "customConfig/GLF-Apps/alpha/alpha.nix",
                "customConfig/GLF-Apps/alpha/extra.nix",
                "customConfig/GLF-Apps/beta/beta.nix"
            ]
        );
        let modules = index_modules(&all, |p| !p.as_str().contains("extra"));
        assert_eq!(modules, ["./alpha/alpha.nix", "./beta/beta.nix"]);
    }

    #[test]
    fn wiring_added_when_a_panel_writes_glf_apps() {
        let st = state(Some(INSTALLER));
        let ops = wiring_ops(
            &st,
            &[&A, &B],
            &[write("customConfig/GLF-Apps/beta/beta.nix")],
            &TextEditor,
        )
        .unwrap();
        assert_eq!(ops.len(), 2);
        match &ops[0] {
            FileOp::Write { path, content, .. } => {
                assert_eq!(path.as_str(), GLF_APPS_INDEX);
                assert!(content.contains("./beta/beta.nix"));
                assert!(!content.contains("alpha"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&ops[1], FileOp::AddImport { import, .. } if import == "./GLF-Apps"));
        // Rien à faire si aucun fichier de GLF-Apps/ n'est touché.
        assert!(
            wiring_ops(&st, &[&A], &[write("customized.nix")], &TextEditor)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn wiring_is_idempotent() {
        let mut st = state(Some("{ lib, ... }:\n{\n  imports = [ ./GLF-Apps ];\n}\n"));
        st.existing_modules
            .insert(p("customConfig/GLF-Apps/beta/beta.nix"));
        let index = TextEditor
            .render_index(&["./beta/beta.nix".to_owned()])
            .unwrap();
        st.index = ReadFile::new(p(GLF_APPS_INDEX), Some(index.into_bytes()));
        let ops = wiring_ops(
            &st,
            &[&A, &B],
            &[write("customConfig/GLF-Apps/beta/beta.nix")],
            &TextEditor,
        )
        .unwrap();
        assert!(ops.is_empty(), "{ops:?}");
    }

    #[test]
    fn deleted_modules_leave_the_index() {
        let mut st = state(Some("{\n  imports = [ ./GLF-Apps ];\n}\n"));
        st.existing_modules
            .insert(p("customConfig/GLF-Apps/beta/beta.nix"));
        let delete = FileOp::Delete {
            path: p("customConfig/GLF-Apps/beta/beta.nix"),
            expected: ExpectedFile::Absent,
        };
        let ops = wiring_ops(&st, &[&B], &[delete], &TextEditor).unwrap();
        assert!(matches!(&ops[0], FileOp::Write { content, .. } if !content.contains("beta.nix")));
    }

    #[test]
    fn manual_import_blocks_glf_apps_panels() {
        for bad in [None, Some("{ lib, ... }: lib.mkMerge [ { } ]\n")] {
            let st = state(bad);
            let err = wiring_ops(
                &st,
                &[&B],
                &[write("customConfig/GLF-Apps/beta/beta.nix")],
                &TextEditor,
            )
            .unwrap_err();
            assert!(matches!(err, WiringError::ManualImport(_)));
            assert!(matches!(
                glf_apps_import_status(&st, &TextEditor),
                ImportStatus::Manual(_)
            ));
        }
    }

    #[test]
    fn report_issues() {
        let st = state(Some(INSTALLER));
        let report = WiringReport {
            glf_apps_import: glf_apps_import_status(&st, &TextEditor),
            custom_config_imported: Some(false),
            privileges: vec![],
        };
        assert_eq!(report.glf_apps_import, ImportStatus::Missing);
        assert!(!report.apply_blocked());
        assert!(!report.glf_apps_blocked());
        assert_eq!(report.issues().len(), 2);
    }
}
