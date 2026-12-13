//! Outils partagés des tests boîte noire de `glfos-system` (TEST-02).
#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Racine du dépôt.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Faux programme de `tests/fixtures/bin/`.
pub fn fake(name: &str) -> PathBuf {
    repo_root().join("tests/fixtures/bin").join(name)
}

/// Bac à sable temporaire (supprimé à la fin du test).
pub fn sandbox() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("glfos-cc-test02-")
        .tempdir()
        .expect("temporary directory")
}

/// Copie un faux programme dans `dir` (exécutable) et renvoie son chemin.
pub fn install_fake(dir: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let dst = dir.join(name);
    write_exec_bytes(&dst, &std::fs::read(fake(name)).unwrap());
    dst
}

/// Écrit un script exécutable (voir [`write_exec_bytes`]).
pub fn write_script(path: &Path, content: &str) {
    write_exec_bytes(path, content.as_bytes());
}

/// Droits d'un chemin (sans suivre les liens).
pub fn mode(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .unwrap()
        .permissions()
        .mode()
        & 0o7777
}

/// Vrai si les tests tournent en root (certains refus de droits n'existent pas).
pub fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// Noms des entrées d'un dossier, triés.
pub fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Crée un exécutable **dans un processus fils** (`sh -c 'cat > …'`).
///
/// Écrit depuis le processus de test, le fichier serait ouvert en écriture
/// quand un autre test fait un `fork` : le fils hérite du descripteur
/// jusqu'à son `exec`, et lancer le script échoue alors par intermittence
/// avec `ETXTBSY` (« Text file busy »). Ici, aucun descripteur du fichier
/// n'existe jamais dans le processus de test.
pub fn write_exec_bytes(path: &Path, content: &[u8]) {
    use std::io::Write;
    let sh = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("sh"))
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("/bin/sh"));
    let mut child = std::process::Command::new(sh)
        .args(["-c", "cat > \"$1\" && chmod 0755 \"$1\"", "sh"])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(content).unwrap();
    assert!(child.wait().unwrap().success(), "{}", path.display());
}

/// Vrai si un `flock` pris ici (ou, avec `external`, par un processus fils
/// `flock(1)`) apparaît dans `/proc/locks` avec le bon périphérique et le bon
/// inode. Ce n'est pas le cas dans le bac à sable de `nix build`
/// (BUG-INTEG-00-003) : les tests de verrou se sautent alors, avec un message,
/// au lieu d'échouer. Les assertions des tests restent intactes.
pub fn proc_locks_show_flock(external: bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::Builder::new()
        .prefix("glfos-cc-probe-")
        .tempdir()
        .expect("temporary directory");
    let path = dir.path().join("probe.lock");
    let file = std::fs::File::create(&path).unwrap();
    let meta = file.metadata().unwrap();
    let needle = format!(
        "{:02x}:{:02x}:{}",
        rustix::fs::major(meta.dev()),
        rustix::fs::minor(meta.dev()),
        meta.ino()
    );
    let mut holder = None;
    if external {
        holder = std::process::Command::new("bash")
            .args([
                "-c",
                "exec 9>\"$1\"; flock --nonblock 9 && sleep 5",
                "probe",
            ])
            .arg(&path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok();
    } else {
        rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive).unwrap();
    }
    let start = std::time::Instant::now();
    let mut seen = false;
    while start.elapsed() < std::time::Duration::from_secs(2) {
        let locks = std::fs::read_to_string("/proc/locks").unwrap_or_default();
        if locks.lines().any(|l| l.contains(&needle)) {
            seen = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if let Some(mut child) = holder {
        let _ = child.kill();
        let _ = child.wait();
    }
    seen
}

/// Saute le test (retour anticipé) si les verrous ne sont pas visibles dans
/// `/proc/locks`.
#[macro_export]
macro_rules! skip_unless_locks_visible {
    ($external:expr) => {
        if !$crate::common::proc_locks_show_flock($external) {
            eprintln!(
                "/proc/locks ne montre pas les verrous (bac à sable de build ?) : test sauté"
            );
            return;
        }
    };
}
