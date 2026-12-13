//! Outils communs aux tests internes.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Écrit un script exécutable dans un processus fils (`sh`), pour qu'aucun
/// descripteur en écriture n'existe dans le processus de test : un `fork`
/// concurrent ne peut pas en hériter, donc pas d'`ETXTBSY` au lancement.
pub fn write_exec_script(path: &Path, content: &str) {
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
    child
        .stdin
        .take()
        .unwrap()
        .write_all(content.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success(), "{}", path.display());
}
