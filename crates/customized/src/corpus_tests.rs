//! Tests sur le corpus de `tests/corpus/` (TEST-00) : relire puis réécrire
//! sans modification redonne les mêmes octets, et le Nix écrit est celui de
//! glf-customizer (`expected/legacy/glf-customizer/`).

use crate::advanced::AdvancedCatalog;
use crate::state::{parse_customized, parse_state, render_state, State};
use crate::writer::{
    analyze, persistent_body, plan_managed, plan_persistent, Edit, EditError, ManagedInput, Style,
};
use glfos_nix::NixDocument;

macro_rules! corpus {
    ($path:literal) => {
        include_str!(concat!("../../../tests/corpus/", $path))
    };
}

const REAL_ADVANCED: &str = corpus!("customized/glf-customizer-0.3-real-advanced.nix");
const BACKUP_0_2: &str = corpus!("customized/glf-customizer-0.2-real-catalog-backup.nix");
const FLAT_0_1: &str = corpus!("customized/glf-customizer-0.1-flat-region.nix");
const NO_MARKERS: &str = corpus!("customized/no-markers.nix");
const HAND_EDITED: &str = corpus!("customized/hand-edited-outside-region-foreign-imports.nix");
const PERSISTENT: &str = corpus!("customized/glf-customizer-0.3-persistent-hostname-accounts.nix");
const ADVANCED_JSON: &str = corpus!("customizer-catalog/advanced-without-accounts.json");

fn legacy(name: &str) -> String {
    let text = match name {
        "fresh-install-overrides" => {
            corpus!("expected/legacy/glf-customizer/apply-dry-run/fresh-install-overrides.json")
        }
        "hostname-set" => {
            corpus!("expected/legacy/glf-customizer/apply-dry-run/hostname-set.json")
        }
        "reapply-real-advanced" => {
            corpus!("expected/legacy/glf-customizer/apply-dry-run/reapply-real-advanced.json")
        }
        "upgrade-from-0.1-flat-region" => {
            corpus!(
                "expected/legacy/glf-customizer/apply-dry-run/upgrade-from-0.1-flat-region.json"
            )
        }
        "upgrade-from-0.2-backup" => {
            corpus!("expected/legacy/glf-customizer/apply-dry-run/upgrade-from-0.2-backup.json")
        }
        other => panic!("{other}"),
    };
    let json: serde_json::Value = serde_json::from_str(text).unwrap();
    json["customized_nix"].as_str().unwrap().to_owned()
}

fn input<'a>(
    profile: &'a str,
    desktop: &'a str,
    overrides: &'a [(String, bool)],
    advanced: &'a [(String, String)],
) -> ManagedInput<'a> {
    ManagedInput {
        profile,
        desktop,
        overrides,
        advanced,
    }
}

fn ov(items: &[(&str, bool)]) -> Vec<(String, bool)> {
    items.iter().map(|(p, v)| ((*p).to_owned(), *v)).collect()
}

fn whole(edit: Edit, existing: Option<&str>) -> String {
    edit.apply(existing).unwrap()
}

fn parses(text: &str) {
    NixDocument::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
}

#[test]
fn fresh_file_is_the_legacy_template() {
    let overrides = ov(&[
        ("communication.apps.discord.enable", true),
        ("gaming.enable", false),
        ("office.enable", true),
    ]);
    let edit = plan_managed(None, &input("standard", "plasma", &overrides, &[])).unwrap();
    assert_eq!(whole(edit, None), legacy("fresh-install-overrides"));
}

#[test]
fn rewriting_an_existing_region_gives_the_legacy_bytes() {
    let overrides = ov(&[("communication.enable", true)]);
    let edit = plan_managed(Some(BACKUP_0_2), &input("mini", "gnome", &overrides, &[])).unwrap();
    assert_eq!(
        whole(edit, Some(BACKUP_0_2)),
        legacy("upgrade-from-0.2-backup")
    );

    let catalog = AdvancedCatalog::parse(ADVANCED_JSON).unwrap().0;
    let selection = crate::Selection {
        mode: Some(true),
        values: [("plymouth-theme".to_owned(), "rising".to_owned())].into(),
    };
    let advanced = catalog.assignments(&selection);
    let edit = plan_managed(
        Some(REAL_ADVANCED),
        &input("mini", "gnome", &overrides, &advanced),
    )
    .unwrap();
    assert!(
        matches!(edit, Edit::Region { .. }),
        "header already has options"
    );
    assert_eq!(
        whole(edit, Some(REAL_ADVANCED)),
        legacy("reapply-real-advanced")
    );
}

#[test]
fn hostname_goes_to_the_persistent_region() {
    let catalog = AdvancedCatalog::parse(ADVANCED_JSON).unwrap().0;
    let selection = crate::Selection {
        mode: Some(true),
        values: [("hostname".to_owned(), "glf-laptop".to_owned())].into(),
    };
    let advanced = catalog.assignments(&selection);
    let managed =
        plan_managed(Some(REAL_ADVANCED), &input("mini", "gnome", &[], &advanced)).unwrap();
    let mid = whole(managed, Some(REAL_ADVANCED));
    let (path, value) = catalog.text_assignment(&selection).unwrap();
    let body = persistent_body(Some((&path, &value)), &Default::default()).unwrap();
    let edit = plan_persistent(Some(&mid), Some(&body)).unwrap().unwrap();
    assert!(
        matches!(edit, Edit::Whole(_)),
        "the region does not exist yet"
    );
    assert_eq!(whole(edit, Some(&mid)), legacy("hostname-set"));
}

#[test]
fn flat_0_1_region_is_upgraded_with_options_in_the_header() {
    let overrides = ov(&[("gaming.enable", true)]);
    let edit = plan_managed(Some(FLAT_0_1), &input("standard", "gnome", &overrides, &[])).unwrap();
    assert!(matches!(edit, Edit::Whole(_)));
    assert_eq!(
        whole(edit, Some(FLAT_0_1)),
        legacy("upgrade-from-0.1-flat-region")
    );
}

#[test]
fn a_file_without_markers_is_kept_and_the_region_added() {
    // Le corpus règle déjà `glf.profile` à la main : refusé (voir plus bas).
    // Ici, un fichier sans marqueurs dont les réglages ne recoupent pas la région.
    let text = "# Variante construite\n{ lib, ... }:\n{\n  services.flatpak.enable = true;\n  glf.features.office.enable = lib.mkForce true;\n}\n";
    let overrides = ov(&[("gaming.enable", false)]);
    let edit = plan_managed(Some(text), &input("mini", "gnome", &overrides, &[])).unwrap();
    let out = whole(edit, Some(text));
    // Le réglage de l'utilisateur est toujours là, la région est ajoutée.
    assert!(out.contains("  glf.features.office.enable = lib.mkForce true;\n"));
    assert!(out.starts_with("# Variante construite"));
    assert!(out.contains("  # >>> glf-customizer managed >>>\n"));
    parses(&out);
    // Le fichier a des réglages propres au premier niveau : forme plate.
    assert_eq!(analyze(text).unwrap().style(), Style::Flat);
    assert!(!out.contains("config = lib.mkMerge"));
    // Relu : le profil de la région est celui qu'on vient d'écrire.
    assert_eq!(
        parse_customized(&out, None).profile.as_deref(),
        Some("mini")
    );
}

#[test]
fn a_key_already_set_outside_the_region_is_refused_by_name() {
    // BUG-TEST-13-001 : le corpus règle `glf.profile` hors région.
    let overrides = ov(&[("gaming.enable", true)]);
    assert_eq!(
        plan_managed(
            Some(NO_MARKERS),
            &input("standard", "gnome", &overrides, &[])
        ),
        Err(EditError::DuplicateSetting("glf.profile".into()))
    );
    let message = EditError::DuplicateSetting("glf.profile".into()).to_string();
    assert!(message.contains("`glf.profile`") && message.contains("by hand"));
}

#[test]
fn duplicates_are_found_in_dotted_and_nested_notation() {
    let run = |text: &str, overrides: &[(String, bool)]| {
        plan_managed(Some(text), &input("mini", "gnome", overrides, &[]))
    };
    // Imbriquée.
    let nested = "{ lib, ... }:\n{\n  glf = { profile = \"mini\"; };\n}\n";
    assert_eq!(
        run(nested, &[]),
        Err(EditError::DuplicateSetting("glf.profile".into()))
    );
    // Pointée, sur la surcharge d'une fonctionnalité.
    let dotted = "{ lib, ... }:\n{\n  glf.features.gaming.enable = true;\n}\n";
    let overrides = ov(&[("gaming.enable", true)]);
    assert_eq!(
        run(dotted, &overrides),
        Err(EditError::DuplicateSetting(
            "glf.features.gaming.enable".into()
        ))
    );
    // Valeur non littérale qui couvre une clé voulue.
    let covering = "{ lib, ... }:\n{\n  glf.features.gaming = lib.mkForce { };\n}\n";
    assert_eq!(
        run(covering, &overrides),
        Err(EditError::DuplicateSetting(
            "glf.features.gaming.enable".into()
        ))
    );
    // Un autre attribut de `glf`, ou une autre fonctionnalité : aucun conflit.
    let other = "{ lib, ... }:\n{\n  glf = { features.office.enable = false; };\n}\n";
    assert!(run(other, &overrides).is_ok());
    // Le doublon est aussi refusé quand la région existe déjà.
    let with_region = "{ lib, ... }:\n{\n  glf.profile = \"x\";\n  # >>> glf-customizer managed >>>\n  glf.environment.type = lib.mkForce \"gnome\";\n  # <<< glf-customizer managed <<<\n}\n";
    assert_eq!(
        run(with_region, &[]),
        Err(EditError::DuplicateSetting("glf.profile".into()))
    );
}

#[test]
fn a_module_without_function_header_gains_lib() {
    // BUG-TEST-13-002.
    for text in [
        "{\n  services.flatpak.enable = true;\n}\n",
        "# note\nlet x = 1; in {\n  services.flatpak.enable = true;\n}\n",
    ] {
        let edit = plan_managed(Some(text), &input("mini", "gnome", &[], &[])).unwrap();
        let out = whole(edit, Some(text));
        parses(&out);
        assert!(out.contains("{ lib, ... }:\n"), "{out}");
        assert!(out.contains("# note") || !text.contains("# note"));
        // Relu : l'en-tête n'est pas ajouté une seconde fois.
        let again = whole(
            plan_managed(Some(&out), &input("mini", "gnome", &[], &[])).unwrap(),
            Some(&out),
        );
        assert_eq!(again, out);
    }
}

#[test]
fn settings_added_by_hand_never_make_a_module_nixos_refuses() {
    let overrides = ov(&[("gaming.enable", true)]);
    let edit = plan_managed(
        Some(HAND_EDITED),
        &input("studio", "gnome", &overrides, &[]),
    )
    .unwrap();
    let out = whole(edit, Some(HAND_EDITED));
    parses(&out);
    assert!(out.contains("  environment.systemPackages = [ pkgs.htop ];\n"));
    assert!(out.contains("  services.flatpak.enable = true;\n"));
    assert!(out.contains("  glf.features.gaming.enable = lib.mkForce true;\n"));
    assert!(
        !out.contains("config = lib.mkMerge"),
        "`config` next to other options is refused"
    );
    // Rien de neuf à droite de l'accolade : le fichier se relit identique.
    let again = whole(
        plan_managed(Some(&out), &input("studio", "gnome", &overrides, &[])).unwrap(),
        Some(&out),
    );
    assert_eq!(again, out);
    // `imports` hors région : le nom de la machine ne peut pas être écrit.
    let body = persistent_body(
        Some(("networking.hostName", "glf-host")),
        &Default::default(),
    );
    assert_eq!(
        plan_persistent(Some(HAND_EDITED), body.as_deref()),
        Err(EditError::ForeignImports)
    );
    // Mais rien à écrire : pas d'erreur.
    assert_eq!(plan_persistent(Some(HAND_EDITED), None), Ok(None));
}

#[test]
fn a_foreign_config_attribute_is_refused() {
    let text = "{ lib, ... }:\n{\n  config.services.x.enable = true;\n  # >>> glf-customizer managed >>>\n  # <<< glf-customizer managed <<<\n}\n";
    assert_eq!(
        plan_managed(Some(text), &input("mini", "gnome", &[], &[])),
        Err(EditError::ForeignConfig)
    );
    let broken = "{ lib, ... }:\n{\n  a = ;\n}\n";
    assert!(matches!(
        plan_managed(Some(broken), &input("mini", "gnome", &[], &[])),
        Err(EditError::NotRecognized(_))
    ));
}

#[test]
fn bytes_outside_the_regions_are_kept_crlf_and_no_final_newline() {
    let text = "{ lib, options, ... }:\r\n{\r\n  # >>> glf-customizer managed >>>\r\n  config = lib.mkMerge [\r\n  ];\r\n  # <<< glf-customizer managed <<<\r\n}";
    let overrides = ov(&[("gaming.enable", true)]);
    let edit = plan_managed(Some(text), &input("mini", "gnome", &overrides, &[])).unwrap();
    let out = whole(edit, Some(text));
    assert!(out.starts_with("{ lib, options, ... }:\r\n{\r\n  # >>>"));
    assert!(out.ends_with("<<<\n}"), "no final newline added: {out:?}");
    assert!(out.contains("glf.features.gaming.enable = lib.mkForce true;"));
}

#[test]
fn removing_the_persistent_region_leaves_the_rest() {
    let edit = plan_persistent(Some(PERSISTENT), None).unwrap().unwrap();
    let out = whole(edit, Some(PERSISTENT));
    assert!(!out.contains("persistent"));
    assert!(out.contains("glf.advanced.enable = lib.mkForce true;"));
    parses(&out);
    // Mettre à jour une région existante passe par EditRegion.
    let edit = plan_persistent(Some(PERSISTENT), Some("  imports = [ ];\n"))
        .unwrap()
        .unwrap();
    assert!(matches!(
        edit,
        Edit::Region {
            region: "glf-customizer persistent",
            ..
        }
    ));
}

#[test]
fn corpus_states_round_trip_to_the_same_bytes() {
    let states = [
        corpus!("customizer-state/v1-real-advanced.nix"),
        corpus!("customizer-state/v1-without-advanced.nix"),
        corpus!("customizer-state/v1-escaped-values-unknown-app.nix"),
    ];
    for text in states {
        let state = parse_state(text).unwrap();
        assert_eq!(render_state(&state), text, "{text}");
    }
    // Fichier construit à la main, clés non triées : l'ancien code les triait aussi.
    let unsorted = parse_state(corpus!(
        "customizer-state/v1-advanced-accounts-hostname.nix"
    ))
    .unwrap();
    let once = render_state(&unsorted);
    assert_eq!(render_state(&parse_state(&once).unwrap()), once);
    assert!(parse_state(corpus!("customizer-state/v2-future-format.nix")).is_err());
    assert!(parse_state(corpus!("customizer-state/missing-format.nix")).is_err());
    let escaped = parse_state(corpus!(
        "customizer-state/v1-escaped-values-unknown-app.nix"
    ))
    .unwrap();
    assert_eq!(escaped.advanced.values["hostname"], "a\"b${c}");
    assert!(escaped
        .overrides
        .contains_key("future-group.apps.unknown-app.enable"));
}

#[test]
fn corpus_customized_files_are_read_like_glf_customizer() {
    let catalog = AdvancedCatalog::parse(ADVANCED_JSON).unwrap().0;
    let state: State = parse_customized(REAL_ADVANCED, Some(&catalog));
    assert_eq!(state.advanced.mode, Some(true));
    let hand = parse_customized(HAND_EDITED, None);
    assert_eq!(hand.profile.as_deref(), Some("studio"));
    assert!(hand.overrides["video-production.enable"]);
    assert!(analyze(HAND_EDITED).unwrap().foreign_imports);
    let p = parse_customized(PERSISTENT, None);
    assert!(p.accounts.managed["alice"].admin);
    assert_eq!(p.accounts.managed["bob"].description, "Bob \"B\" Example");
    assert_eq!(p.accounts.extra_groups["glfuser"].len(), 1);
    assert_eq!(
        crate::state::region_hostname(PERSISTENT).as_deref(),
        Some("glf-laptop")
    );
}
