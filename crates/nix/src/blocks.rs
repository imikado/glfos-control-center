//! Blocs `fileSystems."<point>"` de `hardware-configuration.nix` (spec
//! §2.5, §4.6 « Migration »).
//!
//! nix-disk ajoutait ses montages dans `hardware-configuration.nix`, fichier
//! régénéré par `nixos-generate-config`. À la migration, le panneau Disques
//! les reprend dans `GLF-Apps/disks/disks.nix` et ils sont **retirés** de
//! `hardware-configuration.nix` : c'est la seule modification permise de ce
//! fichier (§4.5). Rien ne distingue les montages de nix-disk de ceux de
//! `nixos-generate-config` : tous sauf ceux du système ([`is_system_mount`])
//! sont proposés, chacun décochable par l'utilisateur.
//!
//! Formes reconnues, par l'arbre syntaxique : bloc
//! (`fileSystems."/data" = { … };`), notation pointée
//! (`fileSystems."/data".device = …;` sur plusieurs lignes) et attrset
//! imbriqué (`fileSystems = { "/data" = { … }; };`).
//!
//! ```
//! use glfos_nix::blocks;
//!
//! let src = "{ ... }:\n{\n  fileSystems.\"/\" = { device = \"/dev/sda1\"; fsType = \"ext4\"; };\n  fileSystems.\"/media/data\" = {\n    device = \"/dev/disk/by-uuid/x\";\n    fsType = \"ext4\";\n  };\n  swapDevices = [ ];\n}\n";
//! let found = blocks::migration_candidates(src).unwrap();
//! assert_eq!(found.len(), 1);
//! assert_eq!(found[0].mount_point, "/media/data");
//! assert_eq!(found[0].fs_type(), Some("ext4"));
//!
//! let out = blocks::remove_file_systems(src, &["/media/data"]).unwrap();
//! assert_eq!(out, "{ ... }:\n{\n  fileSystems.\"/\" = { device = \"/dev/sda1\"; fsType = \"ext4\"; };\n  swapDevices = [ ];\n}\n");
//! ```

use std::ops::Range;

use rowan::ast::AstNode;

use crate::syntax::{self, BodyError, Literal, NixDocument, SyntaxError};
use crate::text::{self, Edit};

/// Points de montage du système, jamais proposés à la migration (§4.6).
pub const SYSTEM_MOUNT_POINTS: [&str; 3] = ["/", "/boot", "/nix"];

/// Vrai pour un montage du système : `/`, `/nix`, `/boot` et ce qui est
/// sous `/boot` (`/boot/efi`, partition EFI des anciennes installations).
///
/// ```
/// use glfos_nix::blocks::is_system_mount;
/// assert!(is_system_mount("/boot/efi"));
/// assert!(!is_system_mount("/home"));
/// assert!(!is_system_mount("/bootstrap"));
/// ```
pub fn is_system_mount(mount_point: &str) -> bool {
    SYSTEM_MOUNT_POINTS.contains(&mount_point) || mount_point.starts_with("/boot/")
}

/// Lecture ou retrait impossible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BlocksError {
    /// Fichier mal formé.
    #[error(transparent)]
    Syntax(#[from] SyntaxError),
    /// Le module ne renvoie pas un attrset littéral.
    #[error(transparent)]
    Body(#[from] BodyError),
    /// `fileSystems` est calculé (`lib.mkForce { … }`, `//`…) ou a une clé
    /// dynamique : non modifiable automatiquement.
    #[error("fileSystems is computed (`{0}`), it cannot be edited automatically")]
    Computed(String),
    /// Point de montage absent du fichier.
    #[error("no fileSystems entry for {0}")]
    NotFound(String),
}

/// Un montage déclaré dans le fichier.
#[derive(Debug, Clone, PartialEq)]
pub struct FileSystemBlock {
    /// Point de montage (`/media/data`).
    pub mount_point: String,
    /// Valeur littérale (`{ device = …; fsType = …; options = […]; }`), ou
    /// `None` si une valeur n'est pas littérale (à lire par `nix eval`).
    pub value: Option<Literal>,
    /// Plages d'octets des attributions qui le définissent (une pour un
    /// bloc, plusieurs en notation pointée).
    pub ranges: Vec<Range<usize>>,
}

impl FileSystemBlock {
    fn attr(&self, key: &str) -> Option<&Literal> {
        self.value.as_ref()?.get(key)
    }

    /// `device`, si c'est une chaîne littérale.
    pub fn device(&self) -> Option<&str> {
        self.attr("device")?.as_str()
    }

    /// `fsType`, si c'est une chaîne littérale.
    pub fn fs_type(&self) -> Option<&str> {
        self.attr("fsType")?.as_str()
    }

    /// `options`, si c'est une liste de chaînes littérales.
    pub fn options(&self) -> Option<Vec<String>> {
        self.attr("options")?.as_string_list()
    }

    /// Vrai pour un montage du système ([`is_system_mount`]).
    pub fn is_system(&self) -> bool {
        is_system_mount(&self.mount_point)
    }
}

/// Tous les montages `fileSystems` de l'attrset renvoyé par le module, dans
/// l'ordre du fichier.
///
/// ```
/// let src = "{ fileSystems.\"/srv\".device = \"/dev/sdb1\"; fileSystems.\"/srv\".fsType = \"ext4\"; }";
/// let all = glfos_nix::blocks::file_systems(src).unwrap();
/// assert_eq!(all[0].device(), Some("/dev/sdb1"));
/// assert_eq!(all[0].ranges.len(), 2);
/// ```
pub fn file_systems(source: &str) -> Result<Vec<FileSystemBlock>, BlocksError> {
    let doc = NixDocument::parse(source)?;
    let body = doc.module_body()?;
    let mut out: Vec<FileSystemBlock> = Vec::new();
    for b in syntax::bindings(&body) {
        if b.path.first().map(String::as_str) != Some("fileSystems") {
            continue;
        }
        if b.path.len() < 2 || b.dynamic {
            return Err(BlocksError::Computed(excerpt(source, &b)));
        }
        let mount_point = b.path[1].clone();
        let range = entry_range(&b);
        match out.iter_mut().find(|f| f.mount_point == mount_point) {
            Some(f) => {
                if !f.ranges.contains(&range) {
                    f.ranges.push(range);
                }
            }
            None => out.push(FileSystemBlock {
                value: syntax::lookup_literal(&body, &["fileSystems", &mount_point]),
                mount_point,
                ranges: vec![range],
            }),
        }
    }
    Ok(out)
}

/// Montages proposés à la migration : tous sauf ceux du système.
pub fn migration_candidates(source: &str) -> Result<Vec<FileSystemBlock>, BlocksError> {
    Ok(file_systems(source)?
        .into_iter()
        .filter(|f| !f.is_system())
        .collect())
}

/// Attribution à retirer pour ce montage : la première, de l'extérieur vers
/// l'intérieur, dont le chemin cumulé atteint le point de montage. Elle ne
/// concerne que lui.
fn entry_range(b: &syntax::Binding) -> Range<usize> {
    let mut depth = 0;
    for entry in &b.entries {
        depth += entry.attrpath().map_or(0, |p| p.attrs().count());
        if depth >= 2 {
            return syntax::byte_range(entry.syntax());
        }
    }
    // Inaccessible : un chemin de longueur ≥ 2 atteint toujours la
    // profondeur 2 ; on se replie sur l'attribution la plus intérieure.
    b.entries
        .last()
        .map_or(0..0, |e| syntax::byte_range(e.syntax()))
}

fn excerpt(source: &str, b: &syntax::Binding) -> String {
    b.entries
        .first()
        .map(|e| syntax::text_of(source, e.syntax()))
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect()
}

/// Retire les montages `mount_points`, ligne par ligne ; le reste du fichier
/// est conservé à l'octet près. Erreur si un point de montage est absent :
/// le plan de migration ne correspond plus au fichier.
///
/// ```
/// use glfos_nix::blocks::{remove_file_systems, BlocksError};
/// let src = "{\n  fileSystems.\"/a\".device = \"x\";\n  fileSystems.\"/a\".fsType = \"ext4\";\n  b = 1;\n}\n";
/// assert_eq!(remove_file_systems(src, &["/a"]).unwrap(), "{\n  b = 1;\n}\n");
/// assert_eq!(remove_file_systems(src, &["/z"]), Err(BlocksError::NotFound("/z".into())));
/// ```
pub fn remove_file_systems(source: &str, mount_points: &[&str]) -> Result<String, BlocksError> {
    let all = file_systems(source)?;
    let mut edits = Vec::new();
    for mp in mount_points {
        let block = all
            .iter()
            .find(|f| f.mount_point == *mp)
            .ok_or_else(|| BlocksError::NotFound((*mp).to_owned()))?;
        for r in &block.ranges {
            edits.push(Edit::delete(text::removal_range(source, r.clone())));
        }
    }
    let out = text::apply_edits(source, edits);
    NixDocument::parse(&out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NIX_DISK: &str = "{ config, lib, pkgs, modulesPath, ... }:\n\n{\n  imports =\n    [ (modulesPath + \"/installer/scan/not-detected.nix\")\n    ];\n\n  fileSystems.\"/\" =\n    { device = \"/dev/disk/by-uuid/00000000-0000-4000-8000-0000000000a1\";\n      fsType = \"ext4\";\n    };\n  fileSystems.\"/boot\" =\n    { device = \"/dev/disk/by-uuid/AAAA-0001\";\n      fsType = \"vfat\";\n      options = [ \"fmask=0022\" \"dmask=0022\" ];\n    };\n  fileSystems.\"/media/data\" = {\n    device = \"/dev/disk/by-uuid/00000000-0000-4000-8000-000000000f11\";\n    fsType = \"ext4\";\n    options = [ \"defaults\" \"nofail\" \"x-gvfs-show\" ];\n  };\n  fileSystems.\"/srv/data\" = {\n    device = \"/dev/disk/by-uuid/00000000-0000-4000-8000-000000000f11\";\n    fsType = \"ext4\";\n  };\n\n}\n";

    fn ok<T>(r: Result<T, BlocksError>) -> T {
        r.unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn nix_disk_mounts_are_found_and_removed() {
        let c = ok(migration_candidates(NIX_DISK));
        let names: Vec<_> = c.iter().map(|f| f.mount_point.as_str()).collect();
        assert_eq!(names, ["/media/data", "/srv/data"]);
        assert_eq!(
            c[0].options(),
            Some(vec![
                "defaults".into(),
                "nofail".into(),
                "x-gvfs-show".into()
            ])
        );
        let out = ok(remove_file_systems(NIX_DISK, &["/media/data", "/srv/data"]));
        assert!(out.ends_with("      options = [ \"fmask=0022\" \"dmask=0022\" ];\n    };\n\n}\n"));
        assert!(ok(migration_candidates(&out)).is_empty());
        // Seuls les blocs retirés manquent.
        let rest = ok(remove_file_systems(NIX_DISK, &["/srv/data"]));
        assert!(rest.contains("/media/data"));
    }

    #[test]
    fn nested_form() {
        let src = "{\n  fileSystems = {\n    \"/\" = { device = \"a\"; };\n    \"/data\" = { device = \"b\"; };\n  };\n}\n";
        let out = ok(remove_file_systems(src, &["/data"]));
        assert_eq!(
            out,
            "{\n  fileSystems = {\n    \"/\" = { device = \"a\"; };\n  };\n}\n"
        );
    }

    #[test]
    fn computed_file_systems_are_refused() {
        let src = "{ lib, ... }: { fileSystems = lib.mkForce { }; }";
        assert!(matches!(file_systems(src), Err(BlocksError::Computed(_))));
        let src = "{ fileSystems.${x} = { }; }";
        assert!(matches!(file_systems(src), Err(BlocksError::Computed(_))));
    }

    #[test]
    fn non_literal_values_are_listed_without_value() {
        let src = "{ config, ... }: { fileSystems.\"/x\" = { device = config.foo; }; }";
        let all = ok(file_systems(src));
        assert_eq!(all[0].value, None);
        assert_eq!(all[0].device(), None);
    }
}
