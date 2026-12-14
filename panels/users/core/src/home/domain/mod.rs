//! Domaine de la fonctionnalité `home` : décision sur le dossier personnel
//! d'un compte supprimé (le garder ou l'effacer). **Sans E/S** (§4.1, §4.8).
//!
//! L'effacement lui-même est une action root soumise aux garde-fous du
//! helper (processus de l'UID, montages de session, dossier de l'UID, pas de
//! lien symbolique, pas de point de montage) : voir `crate::privileged`.

use std::collections::BTreeMap;

/// Décisions par compte supprimé : `true` = effacer le dossier personnel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HomeDecisions {
    delete_home: BTreeMap<String, bool>,
    /// L'application des comptes demande un redémarrage (`boot`) : le compte
    /// existe jusqu'au redémarrage et le helper garde son dossier.
    boot: bool,
}

impl HomeDecisions {
    /// Charge le mode de reconstruction des comptes.
    pub fn load(&mut self, boot: bool) {
        self.delete_home.clear();
        self.boot = boot;
    }

    /// Oublie tout.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    /// Revient à l'état chargé.
    pub fn discard(&mut self) {
        self.delete_home.clear();
    }

    /// Décision pour un compte supprimé.
    pub fn decide(&mut self, name: &str, delete_home: bool) {
        self.delete_home.insert(name.to_owned(), delete_home);
    }

    /// Oublie la décision (suppression annulée).
    pub fn forget(&mut self, name: &str) {
        self.delete_home.remove(name);
    }

    /// Le dossier de ce compte doit être effacé.
    pub fn deletes_home(&self, name: &str) -> bool {
        self.delete_home.get(name).copied().unwrap_or(false)
    }

    /// Comptes dont le dossier sera effacé.
    pub fn homes_to_delete(&self) -> impl Iterator<Item = &String> {
        self.delete_home
            .iter()
            .filter(|(_, delete)| **delete)
            .map(|(name, _)| name)
    }

    /// Un effacement demandé sera reporté : l'application part en `boot`, le
    /// compte existe jusqu'au redémarrage et son dossier est gardé.
    pub fn deferred(&self) -> bool {
        self.boot && self.homes_to_delete().next().is_some()
    }

    /// Des décisions attendent d'être appliquées.
    pub fn changed(&self) -> bool {
        !self.delete_home.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_are_per_account_and_can_be_forgotten() {
        let mut home = HomeDecisions::default();
        home.decide("bob", true);
        home.decide("alice", false);
        assert!(home.deletes_home("bob") && !home.deletes_home("alice") && !home.deletes_home("x"));
        assert_eq!(home.homes_to_delete().count(), 1);
        home.forget("bob");
        assert!(!home.deletes_home("bob"));
        home.discard();
        assert!(!home.changed());
    }

    #[test]
    fn a_reboot_defers_the_deletion_of_a_folder() {
        let mut home = HomeDecisions::default();
        home.load(true);
        home.decide("bob", false);
        assert!(!home.deferred());
        home.decide("bob", true);
        assert!(home.deferred());
        home.load(false);
        home.decide("bob", true);
        assert!(!home.deferred());
    }
}

/// Montages FUSE de session qu'un compte peut laisser sous son dossier : les
/// migrations de glf-update lancent `runuser` par compte, et GIO démarre alors
/// `gvfsd-fuse` sur `~/.gvfs`.
pub const SESSION_FUSE: &[&str] = &["fuse.gvfsd-fuse", "fuse.portal"];

/// Décode un chemin de `/proc/self/mountinfo` (`\040` pour une espace…).
fn unescape_mount_path(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let octal = bytes.get(i + 1..i + 4).and_then(|d| {
            std::str::from_utf8(d)
                .ok()
                .and_then(|d| u8::from_str_radix(d, 8).ok())
        });
        match (bytes[i], octal) {
            (b'\\', Some(byte)) => {
                out.push(byte);
                i += 4;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Points de montage situés sur `path` ou en dessous.
pub fn mounts_under(path: &std::path::Path, mountinfo: &str) -> Vec<std::path::PathBuf> {
    mountinfo
        .lines()
        .filter_map(|line| line.split(' ').nth(4))
        .map(|field| std::path::PathBuf::from(unescape_mount_path(field)))
        .filter(|mount| mount.starts_with(path))
        .collect()
}

/// Montages FUSE de session **strictement** sous `home` (choisis par type et
/// par préfixe), du plus profond au moins profond ; un montage empilé apparaît
/// autant de fois qu'il faut le démonter.
pub fn session_mounts_under(home: &std::path::Path, mountinfo: &str) -> Vec<std::path::PathBuf> {
    let mut mounts: Vec<std::path::PathBuf> = mountinfo
        .lines()
        .filter_map(|line| {
            let (fields, fs_fields) = line.split_once(" - ")?;
            let fstype = fs_fields.split(' ').next()?;
            let mount = std::path::PathBuf::from(unescape_mount_path(fields.split(' ').nth(4)?));
            (SESSION_FUSE.contains(&fstype) && mount != home && mount.starts_with(home))
                .then_some(mount)
        })
        .collect();
    mounts.sort_by(|a, b| {
        b.components()
            .count()
            .cmp(&a.components().count())
            .then_with(|| b.cmp(a))
    });
    mounts
}

#[cfg(test)]
mod mount_tests {
    use std::path::{Path, PathBuf};

    use super::*;

    const INFO: &str = "\
36 25 0:30 / /home/bob/.gvfs rw,nosuid - fuse.gvfsd-fuse gvfsd-fuse rw
37 25 0:31 / /home/bob/.gvfs/deep rw - fuse.gvfsd-fuse gvfsd-fuse rw
38 25 0:32 / /home/bob/my\\040disk rw - ext4 /dev/sdb1 rw
39 25 0:33 / /home/bobby/.gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw
40 25 0:34 / /home/bob rw - fuse.gvfsd-fuse gvfsd-fuse rw
41 25 0:35 / /home/bob/doc rw - fuse.sshfs me@host: rw
";

    #[test]
    fn session_mounts_are_chosen_by_type_and_strict_prefix() {
        let mounts = session_mounts_under(Path::new("/home/bob"), INFO);
        assert_eq!(
            mounts,
            [
                PathBuf::from("/home/bob/.gvfs/deep"),
                PathBuf::from("/home/bob/.gvfs")
            ],
            "deepest first; ext4 and sshfs are not session mounts; /home/bobby and the home itself are excluded"
        );
    }

    #[test]
    fn any_mount_under_the_folder_is_found() {
        let found = mounts_under(Path::new("/home/bob"), INFO);
        assert!(found.contains(&PathBuf::from("/home/bob/my disk")));
        assert!(found.contains(&PathBuf::from("/home/bob")));
        assert!(!found.contains(&PathBuf::from("/home/bobby/.gvfs")));
    }
}
