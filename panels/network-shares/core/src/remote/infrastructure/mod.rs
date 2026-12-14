//! Infrastructure de la fonctionnalité `remote` : écriture des
//! `fileSystems."<point>"` dans `samba.nix` et lecture du même fichier par
//! l'arbre syntaxique (jamais par `nix eval` : un fichier qui utilise `lib`
//! ou `pkgs` se lit comme les autres, contrairement à nix-samba).

use std::collections::BTreeMap;

use glfos_nix::syntax::{bindings, literal};
use glfos_nix::{AttrSet, Expr, Literal, NixDocument};

use super::domain::RemoteShare;

/// Ajoute les `fileSystems."<point>"` de `shares` au corps du module.
pub fn add_file_systems(body: &mut AttrSet, shares: &[RemoteShare]) {
    for share in shares {
        let entry = AttrSet::new()
            .with("device", share.address.as_str())
            .with("fsType", "cifs")
            .with(
                "options",
                Expr::list(share.options().into_iter().map(Expr::string)),
            );
        body.insert_path(&["fileSystems", share.mount_path.as_str()], entry);
    }
}

/// Ce que contient un `samba.nix` relu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedClient {
    /// Montages CIFS reconnus (libellé : dernier composant du point de montage).
    pub shares: Vec<RemoteShare>,
    /// Tout ce qui n'est pas compris : jamais jeté en silence, le panneau
    /// refuse alors d'écraser le fichier.
    pub foreign: Vec<String>,
}

/// Chemins des prérequis du client (écrits par `requirements`), reconnus et
/// ignorés à la lecture.
fn is_prerequisite(path: &[String]) -> bool {
    let starts = |prefix: &[&str]| {
        path.len() >= prefix.len() && path.iter().zip(prefix).all(|(a, b)| a == b)
    };
    starts(&["environment", "systemPackages"]) || starts(&["security", "wrappers"])
}

/// Lit un `samba.nix` (ancien ou généré).
pub fn read(text: &str) -> Result<ParsedClient, String> {
    let doc = NixDocument::parse(text).map_err(|e| e.to_string())?;
    let body = doc.module_body().map_err(|e| e.to_string())?;
    let mut out = ParsedClient::default();
    let mut mounts: BTreeMap<String, BTreeMap<String, Option<Literal>>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for binding in bindings(&body) {
        let shown = binding.path.join(".");
        if binding.dynamic {
            out.foreign.push(shown);
            continue;
        }
        if is_prerequisite(&binding.path) {
            continue;
        }
        match binding.path.as_slice() {
            [root, mount, attr] if root == "fileSystems" => {
                if !mounts.contains_key(mount) {
                    order.push(mount.clone());
                }
                mounts
                    .entry(mount.clone())
                    .or_default()
                    .insert(attr.clone(), literal(&binding.value));
            }
            _ => out.foreign.push(shown),
        }
    }
    for mount in order {
        let attrs = &mounts[&mount];
        let text_of = |key: &str| match attrs.get(key) {
            Some(Some(Literal::String(s))) => Some(s.clone()),
            _ => None,
        };
        let shown = format!("fileSystems.\"{mount}\"");
        let known = attrs
            .keys()
            .all(|k| matches!(k.as_str(), "device" | "fsType" | "options"));
        if !known || attrs.values().any(Option::is_none) {
            out.foreign.push(shown);
            continue;
        }
        if text_of("fsType").as_deref() != Some("cifs") {
            out.foreign.push(format!("{shown} (not a CIFS mount)"));
            continue;
        }
        let Some(device) = text_of("device") else {
            out.foreign.push(format!("{shown} (no device)"));
            continue;
        };
        let options = match attrs.get("options") {
            Some(Some(list)) => match list.as_string_list() {
                Some(list) => list,
                None => {
                    out.foreign.push(format!("{shown} (options)"));
                    continue;
                }
            },
            _ => Vec::new(),
        };
        let label = RemoteShare::default_label(&mount);
        out.shares
            .push(RemoteShare::new(mount, label, device).with_options(&options));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glfos_nix::NixFile;

    fn render(shares: &[RemoteShare]) -> String {
        let mut body = AttrSet::new();
        add_file_systems(&mut body, shares);
        NixFile::module(&["lib", "config", "pkgs"], body)
            .render()
            .unwrap()
    }

    #[test]
    fn written_file_is_read_back() {
        let mut a = RemoteShare::new("/media/nas", "nas", "//nas.example/data");
        a.credentials = "/etc/samba/credentials/nas".into();
        a.uid = Some(1000);
        let b = RemoteShare::new(
            "/media/partage public",
            "partage public",
            "//192.0.2.10/Public Docs",
        );
        let text = render(&[a.clone(), b.clone()]);
        let parsed = read(&text).unwrap();
        assert!(parsed.foreign.is_empty(), "{:?}", parsed.foreign);
        assert_eq!(parsed.shares.len(), 2);
        assert!(parsed.shares.contains(&a));
        assert!(parsed.shares.contains(&b));
        // Relire puis réécrire ne change rien.
        assert_eq!(render(&parsed.shares), text);
    }

    #[test]
    fn a_module_using_lib_is_still_understood_or_refused_never_emptied() {
        let text = "{ lib, ... }:\n{\n  fileSystems.\"/media/nas\" = lib.mkIf true {\n    device = \"//n/d\";\n    fsType = \"cifs\";\n  };\n}\n";
        let parsed = read(text).unwrap();
        assert!(parsed.shares.is_empty());
        assert_eq!(parsed.foreign.len(), 1);
    }

    #[test]
    fn prerequisites_and_empty_files() {
        let setup = "{ pkgs, lib, ... }:\n{\n  environment.systemPackages = [ pkgs.cifs-utils ];\n  security.wrappers.\"mount.cifs\" = {\n    setuid = true;\n    source = \"${lib.getBin pkgs.cifs-utils}/bin/mount.cifs\";\n  };\n}\n";
        let parsed = read(setup).unwrap();
        assert!(parsed.shares.is_empty() && parsed.foreign.is_empty());
        let empty = read("{}").unwrap();
        assert!(empty.shares.is_empty() && empty.foreign.is_empty());
        assert!(read("{ a = ; }").is_err());
        assert!(read("lib.mkMerge [ ]").is_err());
    }

    #[test]
    fn non_cifs_mounts_are_reported() {
        let text = "{ fileSystems.\"/media/nfs\" = { device = \"h:/e\"; fsType = \"nfs\"; options = [ \"nofail\" ]; }; }";
        let parsed = read(text).unwrap();
        assert!(parsed.shares.is_empty());
        assert!(parsed.foreign[0].contains("not a CIFS mount"));
    }
}
