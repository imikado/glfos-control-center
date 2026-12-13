//! Stratégies `proptest` pour les entités communes (spec §8.2,
//! « Propriétés ») : chemins, noms, chaînes arbitraires à échapper.
//!
//! Dans un fichier de test : `proptest! { #[test] fn f(s in
//! strategies::nix_hostile_string()) { … } }`. Hors macro :
//!
//! ```
//! use glfos_panel_testkit::proptest::test_runner::TestRunner;
//! use glfos_panel_testkit::strategies;
//!
//! TestRunner::default()
//!     .run(&strategies::panel_id(), |id| {
//!         assert!(glfos_panel_api::is_valid_panel_id(&id));
//!         Ok(())
//!     })
//!     .unwrap();
//! ```

use glfos_panel_api::{NixosPath, SecretId};
use proptest::prelude::*;

/// Morceaux de texte dangereux pour la génération Nix (interpolation,
/// guillemets, échappements, chaînes `''`, commentaires, fins de ligne,
/// caractères de contrôle, non ASCII).
pub const NIX_HOSTILE_PIECES: &[&str] = &[
    "${",
    "}",
    "$",
    "\"",
    "\\",
    "\\\"",
    "\\$",
    "''",
    "'''",
    "''${",
    "''\\",
    "#",
    "/*",
    "*/",
    ";",
    "{",
    "=",
    "\n",
    "\r",
    "\t",
    "\u{0}",
    "\u{1b}[31m",
    "é",
    "ß",
    "😀",
    "\u{202e}",
    " ",
    "./",
    "../",
    "~",
    "`",
    "$(",
    "rm -rf /",
    "builtins.abort \"x\"",
];

/// Identifiant de panneau valide (`[a-z][a-z0-9-]*`, sans tiret final ni
/// double tiret).
pub fn panel_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,10}(-[a-z0-9]{1,8}){0,2}"
}

/// Composant de chemin sûr (pas de `.`/`..`, pas de `/`).
pub fn path_component() -> impl Strategy<Value = String> + Clone {
    "[A-Za-z0-9_][A-Za-z0-9._ -]{0,15}".prop_filter("no trailing space", |s| !s.ends_with(' '))
}

/// Chemin relatif à `/etc/nixos` valide ([`NixosPath`]).
pub fn nixos_path() -> impl Strategy<Value = NixosPath> {
    prop::collection::vec(path_component(), 1..5).prop_filter_map("valid NixosPath", |parts| {
        NixosPath::new(parts.join("/")).ok()
    })
}

/// Chemin qui doit être **refusé** par [`NixosPath::new`] : absolu, `..`,
/// composant vide, `\`, caractère de contrôle.
pub fn hostile_path() -> impl Strategy<Value = String> {
    let part = path_component();
    prop_oneof![
        part.clone().prop_map(|p| format!("/{p}")),
        part.clone().prop_map(|p| format!("{p}/../{p}")),
        part.clone().prop_map(|p| format!("../{p}")),
        part.clone().prop_map(|p| format!("{p}//{p}")),
        part.clone().prop_map(|p| format!("./{p}")),
        part.clone().prop_map(|p| format!("{p}\\{p}")),
        part.clone().prop_map(|p| format!("{p}\n{p}")),
        part.prop_map(|p| format!("{p}/")),
        Just(String::new()),
    ]
}

/// Point de montage absolu, avec des caractères à échapper (espaces,
/// guillemets, accents, `$`).
pub fn mount_point() -> impl Strategy<Value = String> {
    prop::collection::vec("[A-Za-z0-9_ é\"$'-]{1,12}", 1..4)
        .prop_map(|parts| format!("/{}", parts.join("/")))
}

/// Nom de compte Linux valide (`[a-z_][a-z0-9_-]{0,31}`).
pub fn user_name() -> impl Strategy<Value = String> {
    "[a-z_][a-z0-9_-]{0,31}"
}

/// Nom lisible saisi par l'utilisateur (règle de pare-feu, partage…) :
/// lettres, accents, espaces, ponctuation, deux-points (cas perdus par les
/// anciennes applications, §6).
pub fn display_name() -> impl Strategy<Value = String> {
    "[A-Za-zÀ-ÿ0-9][A-Za-zÀ-ÿ0-9 :'\"#,._()-]{0,30}"
}

/// Identifiant de secret valide ([`SecretId`]).
pub fn secret_id() -> impl Strategy<Value = SecretId> {
    "[a-z0-9][a-z0-9:._-]{0,40}".prop_filter_map("valid SecretId", |s| SecretId::new(s).ok())
}

/// Chaîne arbitraire biaisée vers les pièges de l'échappement Nix : texte
/// quelconque, assemblage de [`NIX_HOSTILE_PIECES`], ou mélange des deux.
/// Aucune de ces chaînes ne doit produire un Nix invalide ni une injection.
pub fn nix_hostile_string() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(NIX_HOSTILE_PIECES);
    let pieces = prop::collection::vec(piece, 0..12).prop_map(|p| p.concat());
    prop_oneof![
        any::<String>(),
        pieces.clone(),
        (pieces, any::<String>(), "[a-z ]{0,8}").prop_map(|(a, b, c)| format!("{c}{a}{b}{a}")),
    ]
}

/// Texte imprimable (sans caractère de contrôle), biaisé vers les pièges Nix :
/// ce que les formulaires acceptent après validation.
pub fn printable_hostile_string() -> impl Strategy<Value = String> {
    nix_hostile_string().prop_map(|s| s.chars().filter(|c| !c.is_control()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    proptest! {
        #[test]
        fn generated_values_are_valid(
            id in panel_id(),
            path in nixos_path(),
            user in user_name(),
            secret in secret_id(),
            mp in mount_point(),
        ) {
            prop_assert!(glfos_panel_api::is_valid_panel_id(&id));
            prop_assert!(NixosPath::new(path.as_str()).is_ok());
            prop_assert!(user.len() <= 32);
            prop_assert!(SecretId::new(secret.as_str()).is_ok());
            prop_assert!(mp.starts_with('/'));
        }

        #[test]
        fn hostile_paths_are_refused(path in hostile_path()) {
            prop_assert!(NixosPath::new(path.clone()).is_err(), "{path:?} accepted");
        }

        #[test]
        fn printable_strings_have_no_control_characters(s in printable_hostile_string()) {
            prop_assert!(!s.chars().any(char::is_control));
        }
    }

    #[test]
    fn hostile_strings_contain_traps() {
        use proptest::strategy::ValueTree;
        use proptest::test_runner::TestRunner;
        let mut runner = TestRunner::deterministic();
        let strategy = nix_hostile_string();
        let samples: Vec<String> = (0..200)
            .map(|_| strategy.new_tree(&mut runner).unwrap().current())
            .collect();
        assert!(samples.iter().any(|s| s.contains("${")));
        assert!(samples.iter().any(|s| s.contains("''")));
        assert!(samples.iter().any(|s| s.contains('"')));
    }
}
