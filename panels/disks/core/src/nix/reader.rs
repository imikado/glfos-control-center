//! Lecture de blocs `fileSystems` par l'arbre syntaxique (jamais par
//! expression régulière, §4.5). Deux usages :
//!
//! - `disks.nix` modifié à la main alors que `settings.json` existe ;
//! - migration « version 0 » : les montages ajoutés par nix-disk dans
//!   `hardware-configuration.nix` (formes en bloc, en notation pointée et en
//!   attrset imbriqué, que `nix-disk` lisait mal : un montage de notation
//!   pointée était attribué au mauvais périphérique, et la réécriture
//!   supprimait tout montage non critique absent de sa liste).
//!
//! Tout ce qui n'est pas reconnu est signalé, jamais ignoré.

use glfos_nix::blocks::{self, FileSystemBlock};
use glfos_nix::Literal;

use crate::shared::MountEntry;

/// Clés d'un bloc que le panneau sait représenter.
const KNOWN_KEYS: &[&str] = &["device", "fsType", "options"];

/// Ce qu'on lit d'un bloc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// Montage reconnu.
    Mount(MountEntry),
    /// Bloc qu'on ne sait pas représenter (clé inconnue, valeur calculée) :
    /// raison lisible. Il doit rester où il est.
    Unsupported {
        /// Point de montage.
        mount_point: String,
        /// Raison.
        reason: String,
    },
}

fn interpret(block: &FileSystemBlock) -> Reading {
    let unsupported = |reason: String| Reading::Unsupported {
        mount_point: block.mount_point.clone(),
        reason,
    };
    let Some(Literal::AttrSet(map)) = &block.value else {
        return unsupported("the value is computed".into());
    };
    if let Some(key) = map
        .keys()
        .map(String::as_str)
        .find(|k| !KNOWN_KEYS.contains(k))
    {
        return unsupported(format!("unsupported option {key:?}"));
    }
    let (Some(device), Some(fs_type)) = (block.device(), block.fs_type()) else {
        return unsupported("device or fsType is missing or not a literal string".into());
    };
    let options = match map.get("options") {
        None => Vec::new(),
        Some(_) => match block.options() {
            Some(options) => options,
            None => return unsupported("options is not a list of literal strings".into()),
        },
    };
    Reading::Mount(MountEntry {
        device: device.to_owned(),
        mount_point: block.mount_point.clone(),
        fs_type: fs_type.to_owned(),
        options,
    })
}

/// Tous les montages d'un fichier, dans l'ordre. Erreur si le fichier n'est
/// pas lisible (syntaxe, `fileSystems` calculé).
pub fn read_all(source: &str) -> Result<Vec<Reading>, String> {
    let found = blocks::file_systems(source).map_err(|e| e.to_string())?;
    Ok(found.iter().map(interpret).collect())
}

/// Réglages du module autres que `fileSystems` (ajoutés à la main) : ils ne
/// seraient pas repris, donc perdus à la régénération.
fn other_settings(source: &str) -> Result<Vec<String>, String> {
    let doc = glfos_nix::NixDocument::parse(source).map_err(|e| e.to_string())?;
    let body = doc.module_body().map_err(|e| e.to_string())?;
    let mut out: Vec<String> = Vec::new();
    for binding in glfos_nix::syntax::bindings(&body) {
        let first = binding.path.first().cloned().unwrap_or_default();
        if first != "fileSystems" && !out.contains(&first) {
            out.push(first);
        }
    }
    Ok(out)
}

/// Montages d un `disks.nix` : tout doit être reconnu.
pub fn read_mounts(source: &str) -> Result<Vec<MountEntry>, String> {
    let mut out = Vec::new();
    let mut foreign = other_settings(source)?;
    for reading in read_all(source)? {
        match reading {
            Reading::Mount(m) => out.push(m),
            Reading::Unsupported {
                mount_point,
                reason,
            } => foreign.push(format!("{mount_point} ({reason})")),
        }
    }
    if foreign.is_empty() {
        Ok(out)
    } else {
        Err(format!(
            "Not understood: {}. Free-form settings belong in customConfig/default.nix.",
            foreign.join(", ")
        ))
    }
}

/// Montages proposés, et blocs non repris (point de montage, raison).
pub type Candidates = (Vec<MountEntry>, Vec<(String, String)>);

/// Montages de `hardware-configuration.nix` proposés à la migration (§4.6) :
/// tous sauf le système (`/`, `/boot`, `/nix` et leurs sous-points). Les
/// blocs non reconnus sont renvoyés à part et restent dans le fichier.
pub fn migration_candidates(source: &str) -> Result<Candidates, String> {
    let mut mounts = Vec::new();
    let mut skipped = Vec::new();
    for reading in read_all(source)? {
        match reading {
            Reading::Mount(m)
                if crate::shared::is_critical_mount(&m.mount_point) || m.mount_point == "/" => {}
            Reading::Mount(m) => mounts.push(m),
            Reading::Unsupported {
                mount_point,
                reason,
            } => {
                if !(crate::shared::is_critical_mount(&mount_point) || mount_point == "/") {
                    skipped.push((mount_point, reason));
                }
            }
        }
    }
    Ok((mounts, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_module_is_read_back() {
        let mounts = vec![MountEntry {
            device: "/dev/disk/by-uuid/1".into(),
            mount_point: "/media/é a".into(),
            fs_type: "ntfs3".into(),
            options: vec!["defaults".into(), "uid=1000".into()],
        }];
        assert_eq!(read_mounts(&crate::nix::render(&mounts)).unwrap(), mounts);
        assert_eq!(read_mounts(&crate::nix::render(&[])).unwrap(), vec![]);
    }

    #[test]
    fn unknown_keys_are_not_dropped() {
        let src = "{ fileSystems.\"/data\" = { device = \"/dev/sdb1\"; fsType = \"ext4\"; neededForBoot = true; }; }";
        assert!(read_mounts(src).unwrap_err().contains("neededForBoot"));
        let (mounts, skipped) = migration_candidates(src).unwrap();
        assert!(mounts.is_empty());
        assert_eq!(skipped[0].0, "/data");
    }

    #[test]
    fn dotted_notation_is_read_per_mount() {
        let src = "{\n  fileSystems.\"/srv/a\".device = \"/dev/disk/by-label/A\";\n  fileSystems.\"/srv/a\".fsType = \"ext4\";\n  fileSystems.\"/srv/b\".device = \"/dev/disk/by-label/B\";\n  fileSystems.\"/srv/b\".fsType = \"xfs\";\n}";
        let (mounts, _) = migration_candidates(src).unwrap();
        assert_eq!(mounts[0].device, "/dev/disk/by-label/A");
        assert_eq!(mounts[1].device, "/dev/disk/by-label/B");
        assert_eq!(mounts[1].fs_type, "xfs");
    }

    #[test]
    fn system_mounts_are_never_candidates() {
        let src = "{ fileSystems.\"/\" = { device = \"/dev/a\"; fsType = \"ext4\"; };\n fileSystems.\"/boot\" = { device = \"/dev/b\"; fsType = \"vfat\"; };\n fileSystems.\"/boot/efi\".device = \"/dev/c\";\n fileSystems.\"/nix\" = { device = \"/dev/d\"; fsType = \"ext4\"; };\n fileSystems.\"/nix/store\" = { device = \"/nix/store\"; fsType = \"none\"; options = [ \"bind\" ]; };\n fileSystems.\"/home\" = { device = \"/dev/e\"; fsType = \"ext4\"; }; }";
        let (mounts, skipped) = migration_candidates(src).unwrap();
        assert_eq!(mounts.len(), 1);
        assert_eq!(mounts[0].mount_point, "/home");
        assert!(skipped.is_empty());
    }

    #[test]
    fn computed_file_systems_are_an_error() {
        assert!(read_all("{ fileSystems = lib.mkForce { }; }").is_err());
        assert!(read_all("{ broken").is_err());
    }
}
