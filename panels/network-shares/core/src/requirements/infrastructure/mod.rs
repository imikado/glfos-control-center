//! Infrastructure de la fonctionnalité `requirements` : écriture des
//! prérequis dans `samba.nix`. Le fichier n'a plus besoin d'être lu par
//! `nix eval` : ce lecteur-ci passe par l'arbre syntaxique.

use glfos_nix::{AttrSet, Expr};

/// Ajoute `cifs-utils` et le wrapper setuid de `mount.cifs` au corps du
/// module (`lib.getExe'` : `mount.cifs` vit dans la sortie `bin` du paquet
/// multi-sorties).
pub fn add_client_prerequisites(body: &mut AttrSet) {
    body.insert_path(
        &["environment", "systemPackages"],
        Expr::list([Expr::var("pkgs.cifs-utils")]),
    );
    let wrapper = AttrSet::new()
        .with("setuid", true)
        .with("owner", "root")
        .with("group", "root")
        .with(
            "source",
            Expr::apply(
                Expr::var("lib.getExe'"),
                [Expr::var("pkgs.cifs-utils"), Expr::string("mount.cifs")],
            ),
        );
    body.insert_path(&["security", "wrappers", "mount.cifs"], wrapper);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::requirements::domain::missing;
    use glfos_nix::NixFile;

    #[test]
    fn generated_prerequisites_are_recognised() {
        let mut body = AttrSet::new();
        add_client_prerequisites(&mut body);
        let text = NixFile::module(&["lib", "pkgs"], body).render().unwrap();
        assert!(
            text.contains("lib.getExe' pkgs.cifs-utils \"mount.cifs\""),
            "{text}"
        );
        assert_eq!(missing(&text).unwrap(), vec![]);
    }
}
