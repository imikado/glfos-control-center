//! `check_wiring` et opérations du socle (spec §4.6 « Branchement », §5.8
//! dernière ligne des pannes) : import `./GLF-Apps`, import `./customConfig`,
//! index `GLF-Apps/default.nix`, helper et `pkexec`. Tests boîte noire
//! (TEST-02), avec le vrai `LocalFileSystem` sur un bac à sable.

// Tests : unwrap/expect hors des fonctions #[test] (outils partagés).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::os::unix::fs::PermissionsExt;

use common::{p, wiring_installer, TextEditor, DESCRIPTORS, INSTALLER};
use glfos_core::contract::{FileInfo, FileKind, FileSystem, PortError};
use glfos_core::usecase::{
    check_privileges, check_wiring, glf_apps_import_status, index_modules, managed_modules,
    read_wiring, wiring_ops, ImportStatus, ReadFile, WiringError,
};
use glfos_core::SystemPaths;
use glfos_panel_api::{ExpectedFile, FileOp, Severity};

/// Système de fichiers minimal sur le vrai disque (le crate `glfos-system`
/// n'est pas une dépendance de `glfos-core`).
struct DiskFs;

fn io(path: &std::path::Path, e: std::io::Error) -> PortError {
    PortError::Io {
        path: path.to_owned(),
        message: e.to_string(),
    }
}

impl FileSystem for DiskFs {
    fn read(&self, path: &std::path::Path) -> Result<Option<Vec<u8>>, PortError> {
        match std::fs::read(path) {
            Ok(c) => Ok(Some(c)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io(path, e)),
        }
    }
    fn metadata(&self, path: &std::path::Path) -> Result<Option<FileInfo>, PortError> {
        use std::os::unix::fs::MetadataExt;
        match std::fs::symlink_metadata(path) {
            Ok(m) => Ok(Some(FileInfo {
                kind: if m.is_file() {
                    FileKind::File
                } else if m.is_dir() {
                    FileKind::Dir
                } else if m.file_type().is_symlink() {
                    FileKind::Symlink
                } else {
                    FileKind::Other
                },
                mode: m.mode() & 0o7777,
                uid: m.uid(),
                gid: m.gid(),
                len: m.len(),
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io(path, e)),
        }
    }
    fn list_dir(&self, _: &std::path::Path) -> Result<Vec<String>, PortError> {
        unreachable!()
    }
    fn write_atomic(&self, _: &std::path::Path, _: &[u8], _: u32) -> Result<(), PortError> {
        unreachable!("check_wiring never writes")
    }
    fn remove_file(&self, _: &std::path::Path) -> Result<(), PortError> {
        unreachable!("check_wiring never writes")
    }
    fn create_dir_all(&self, _: &std::path::Path, _: u32) -> Result<(), PortError> {
        unreachable!("check_wiring never writes")
    }
}

struct Sandbox {
    _tmp: tempfile::TempDir,
    paths: SystemPaths,
}

fn sandbox() -> Sandbox {
    let tmp = tempfile::tempdir().unwrap();
    let mut paths = SystemPaths::under_root(tmp.path());
    std::fs::create_dir_all(paths.etc_nixos.join("customConfig/GLF-Apps/alpha")).unwrap();
    std::fs::write(paths.etc_nixos.join("customConfig/default.nix"), INSTALLER).unwrap();
    std::fs::write(
        paths.etc_nixos.join("configuration.nix"),
        "{\n  imports = [ ./hardware-configuration.nix ./customConfig ];\n}\n",
    )
    .unwrap();
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["pkexec", "helper"] {
        std::fs::write(bin.join(name), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    paths.pkexec = bin.join("pkexec");
    paths.helper = bin.join("helper");
    Sandbox { _tmp: tmp, paths }
}

#[test]
fn fresh_install_reports_a_missing_import_to_add_automatically() {
    let sb = sandbox();
    let state = read_wiring(&DiskFs, &sb.paths, &DESCRIPTORS).unwrap();
    let report = check_wiring(&state, &TextEditor, &DiskFs, &sb.paths);
    assert_eq!(report.glf_apps_import, ImportStatus::Missing);
    assert_eq!(report.custom_config_imported, Some(true));
    assert!(report.privileges.is_empty(), "{:?}", report.privileges);
    assert!(!report.apply_blocked());
    assert!(!report.glf_apps_blocked());
    let issues = report.issues();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].severity, Severity::Warning);
}

#[test]
fn import_present_gives_no_issue() {
    let sb = sandbox();
    std::fs::write(
        sb.paths.etc_nixos.join("customConfig/default.nix"),
        "{ lib, ... }:\n{\n  imports = [ ./GLF-Apps ];\n}\n",
    )
    .unwrap();
    let state = read_wiring(&DiskFs, &sb.paths, &DESCRIPTORS).unwrap();
    let report = check_wiring(&state, &TextEditor, &DiskFs, &sb.paths);
    assert_eq!(report.glf_apps_import, ImportStatus::Present);
    assert!(report.issues().is_empty());
}

#[test]
fn unmanageable_default_nix_blocks_glf_apps_with_the_manual_line() {
    for content in [
        Some("{ lib, ... }: lib.mkMerge [ { } ]\n"),
        Some("{ lib, ... }:\n{\n  imports = [ ./a.nix ] ++ [ ];\n}\n"),
        None,
    ] {
        let sb = sandbox();
        let file = sb.paths.etc_nixos.join("customConfig/default.nix");
        match content {
            Some(c) => std::fs::write(&file, c).unwrap(),
            None => std::fs::remove_file(&file).unwrap(),
        }
        let state = read_wiring(&DiskFs, &sb.paths, &DESCRIPTORS).unwrap();
        let report = check_wiring(&state, &TextEditor, &DiskFs, &sb.paths);
        assert!(
            matches!(report.glf_apps_import, ImportStatus::Manual(_)),
            "{content:?}"
        );
        assert!(report.glf_apps_blocked());
        let issues = report.issues();
        assert!(issues
            .iter()
            .any(|i| i.severity == Severity::Error
                && i.message.contains("imports = [ ./GLF-Apps ];")));
    }
}

#[test]
fn non_utf8_default_nix_is_manual() {
    let sb = sandbox();
    std::fs::write(
        sb.paths.etc_nixos.join("customConfig/default.nix"),
        b"{ \xff }",
    )
    .unwrap();
    let state = read_wiring(&DiskFs, &sb.paths, &DESCRIPTORS).unwrap();
    assert!(matches!(
        glf_apps_import_status(&state, &TextEditor),
        ImportStatus::Manual(_)
    ));
}

#[test]
fn configuration_without_custom_config_is_a_warning() {
    let sb = sandbox();
    std::fs::write(
        sb.paths.etc_nixos.join("configuration.nix"),
        "{\n  imports = [ ./hardware-configuration.nix ];\n}\n",
    )
    .unwrap();
    let state = read_wiring(&DiskFs, &sb.paths, &DESCRIPTORS).unwrap();
    let report = check_wiring(&state, &TextEditor, &DiskFs, &sb.paths);
    assert_eq!(report.custom_config_imported, Some(false));
    assert!(report
        .issues()
        .iter()
        .any(|i| i.message.contains("does not import ./customConfig")));
    // Fichier absent : inconnu, pas d'alerte erronée.
    std::fs::remove_file(sb.paths.etc_nixos.join("configuration.nix")).unwrap();
    let state = read_wiring(&DiskFs, &sb.paths, &DESCRIPTORS).unwrap();
    assert_eq!(
        check_wiring(&state, &TextEditor, &DiskFs, &sb.paths).custom_config_imported,
        None
    );
}

#[test]
fn missing_or_broken_helper_and_pkexec_block_applying() {
    let sb = sandbox();
    std::fs::remove_file(&sb.paths.helper).unwrap();
    std::fs::set_permissions(&sb.paths.pkexec, std::fs::Permissions::from_mode(0o644)).unwrap();
    let issues = check_privileges(&DiskFs, &sb.paths);
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert!(issues.iter().all(|i| i.severity == Severity::Error));
    assert!(issues
        .iter()
        .any(|i| i.path.as_deref() == Some(sb.paths.helper.as_path())));
    let state = read_wiring(&DiskFs, &sb.paths, &DESCRIPTORS).unwrap();
    assert!(check_wiring(&state, &TextEditor, &DiskFs, &sb.paths).apply_blocked());

    // Un dossier à la place du helper : refusé aussi.
    std::fs::create_dir(&sb.paths.helper).unwrap();
    std::fs::set_permissions(&sb.paths.pkexec, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(check_privileges(&DiskFs, &sb.paths).len(), 1);
}

#[test]
fn real_system_pkexec_must_be_setuid_root() {
    // Hors bac à sable, un pkexec non setuid est refusé : on vérifie avec le
    // vrai chemin du système (lecture seule, aucun lancement).
    let mut paths = SystemPaths::system();
    let tmp = tempfile::tempdir().unwrap();
    let fake = tmp.path().join("pkexec");
    std::fs::write(&fake, "").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    paths.pkexec = fake.clone();
    paths.helper = fake;
    let issues = check_privileges(&DiskFs, &paths);
    assert!(
        issues.iter().any(|i| i.message.contains("setuid")),
        "{issues:?}"
    );
}

#[test]
fn index_lists_existing_modules_of_all_panels_in_registry_order() {
    let all: Vec<String> = managed_modules(&DESCRIPTORS)
        .iter()
        .map(|m| m.as_str().to_owned())
        .collect();
    // Triés par identifiant de panneau, `.nix` seulement.
    assert_eq!(
        all,
        [
            "customConfig/GLF-Apps/alpha/alpha.nix",
            "customConfig/GLF-Apps/beta/beta.nix",
            "customConfig/GLF-Apps/delta/delta.nix",
            "customConfig/GLF-Apps/epsilon/epsilon.nix",
            "customConfig/GLF-Apps/gamma/gamma.nix",
        ]
    );
    let mut reversed = DESCRIPTORS.to_vec();
    reversed.reverse();
    assert_eq!(managed_modules(&reversed), managed_modules(&DESCRIPTORS));
    let some = index_modules(&DESCRIPTORS, |p| {
        p.as_str().contains("beta") || p.as_str().contains("gamma")
    });
    assert_eq!(some, ["./beta/beta.nix", "./gamma/gamma.nix"]);
}

#[test]
fn wiring_ops_only_when_glf_apps_is_touched() {
    let state = wiring_installer();
    let outside = FileOp::Write {
        path: p("customized.nix"),
        content: "{ }\n".into(),
        expected: ExpectedFile::Absent,
    };
    assert!(wiring_ops(&state, &DESCRIPTORS, [&outside], &TextEditor)
        .unwrap()
        .is_empty());

    let write = FileOp::Write {
        path: p("customConfig/GLF-Apps/beta/beta.nix"),
        content: "{ }\n".into(),
        expected: ExpectedFile::Absent,
    };
    let ops = wiring_ops(&state, &DESCRIPTORS, [&write], &TextEditor).unwrap();
    assert_eq!(ops.len(), 2);
    let FileOp::Write {
        path,
        content,
        expected,
    } = &ops[0]
    else {
        panic!("{ops:?}")
    };
    assert_eq!(path.as_str(), "customConfig/GLF-Apps/default.nix");
    assert!(content.contains("./beta/beta.nix"));
    assert_eq!(*expected, ExpectedFile::Absent);
    assert!(matches!(&ops[1], FileOp::AddImport { import, .. } if import == "./GLF-Apps"));

    // Index déjà à jour et import présent : rien à faire (idempotent).
    let mut done = state.clone();
    done.index = ReadFile::new(
        p("customConfig/GLF-Apps/default.nix"),
        Some(content.clone().into_bytes()),
    );
    done.custom_default = ReadFile::new(
        p("customConfig/default.nix"),
        Some(b"{ lib, ... }:\n{\n  imports = [ ./GLF-Apps ];\n}\n".to_vec()),
    );
    done.existing_modules
        .insert(p("customConfig/GLF-Apps/beta/beta.nix"));
    assert!(wiring_ops(&done, &DESCRIPTORS, [&write], &TextEditor)
        .unwrap()
        .is_empty());

    // Suppression du dernier module : l'index ne le liste plus.
    let delete = FileOp::Delete {
        path: p("customConfig/GLF-Apps/beta/beta.nix"),
        expected: ExpectedFile::Absent,
    };
    let ops = wiring_ops(&done, &DESCRIPTORS, [&delete], &TextEditor).unwrap();
    let FileOp::Write { content, .. } = &ops[0] else {
        panic!("{ops:?}")
    };
    assert!(!content.contains("beta"));

    // Import impossible : erreur explicite.
    let mut manual = state;
    manual.custom_default = ReadFile::new(p("customConfig/default.nix"), None);
    assert!(matches!(
        wiring_ops(&manual, &DESCRIPTORS, [&write], &TextEditor),
        Err(WiringError::ManualImport(_))
    ));
}

#[test]
fn read_errors_are_errors_never_absent_files() {
    if rustix_is_root() {
        return;
    }
    let sb = sandbox();
    let file = sb.paths.etc_nixos.join("customConfig/default.nix");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let result = read_wiring(&DiskFs, &sb.paths, &DESCRIPTORS);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(result.is_err());
}

fn rustix_is_root() -> bool {
    std::fs::metadata("/proc/self")
        .map(|m| std::os::unix::fs::MetadataExt::uid(&m) == 0)
        .unwrap_or(false)
}
