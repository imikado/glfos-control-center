//! Bogues hérités de glf-customizer **non reproduits** (spec §6.4, README de
//! `crates/customized` et du panneau Personnalisation, écarts voulus 1 à 3).
//!
//! 1. un fichier sans marqueurs n'est pas remplacé ;
//! 2. une région à côté de réglages faits à la main donne un module valide ;
//! 3. un module qui définit `config` lui-même est refusé ;
//! 4. fins de ligne CRLF et absence de fin de ligne finale conservées à l'octet.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types
)]

mod common;

use common::*;
use glfos_customized::accounts::Accounts;
use glfos_customized::state::{parse_customized, HOSTNAME_OPTION};
use glfos_customized::writer::{
    analyze, persistent_body, plan_managed, plan_persistent, Edit, EditError, ManagedInput, Style,
    MANAGED_REGION, PERSISTENT_REGION,
};

fn ov() -> Vec<(String, bool)> {
    overrides(&[("gaming.enable", true), ("office.enable", false)])
}

// ---------- 1. fichier sans marqueurs ----------

#[test]
fn a_file_without_markers_is_not_replaced() {
    let existing = no_markers_variant();
    let out = write_managed(Some(&existing), "standard", "gnome", &ov(), &[]).unwrap();
    // Chaque ligne que l'utilisateur avait écrite est toujours là, dans l'ordre.
    let mut from = 0;
    for line in existing.lines().filter(|l| !l.is_empty()) {
        let at = out[from..]
            .find(line)
            .unwrap_or_else(|| panic!("ligne perdue : {line:?}\n{out}"));
        from += at + line.len();
    }
    assert!(out.contains("# >>> glf-customizer managed >>>"));
    assert!(out.contains("# <<< glf-customizer managed <<<"));
}

#[test]
fn a_setting_defined_by_hand_and_by_the_region_is_refused_not_duplicated() {
    // `no-markers.nix` règle déjà `glf.profile` à la main : la région l'écrirait en double
    // (Nix : « attribute already defined »). BUG-TEST-13-001 : écriture refusée, clé nommée.
    let existing = corpus("customized/no-markers.nix");
    assert_eq!(
        write_managed(Some(&existing), "standard", "gnome", &ov(), &[]),
        Err(EditError::DuplicateSetting("glf.profile".into()))
    );
}

#[test]
fn a_file_without_markers_gives_a_module_nix_accepts() {
    let existing = no_markers_variant();
    let out = write_managed(Some(&existing), "standard", "gnome", &ov(), &[]).unwrap();
    assert_parses(&out);
    assert_nix_valid(&out);
}

#[test]
fn a_file_without_markers_is_stable_once_the_region_is_added() {
    let existing = no_markers_variant();
    let once = write_managed(Some(&existing), "standard", "gnome", &ov(), &[]).unwrap();
    let twice = write_managed(Some(&once), "standard", "gnome", &ov(), &[]).unwrap();
    assert_eq!(once, twice);
    // Retirer ce que Personnalisation a ajouté redonne le fichier de l'utilisateur.
    assert_eq!(outside_regions(&once).trim_end(), existing.trim_end());
}

#[test]
fn the_region_is_read_back_from_a_file_that_had_no_markers() {
    let existing = no_markers_variant();
    let out = write_managed(Some(&existing), "studio", "plasma", &ov(), &[]).unwrap();
    let state = parse_customized(&out, None);
    assert_eq!(state.profile.as_deref(), Some("studio"));
    assert_eq!(state.desktop.as_deref(), Some("plasma"));
    assert!(state.overrides["gaming.enable"]);
}

// ---------- 2. région à côté de réglages faits à la main ----------

#[test]
fn a_region_next_to_hand_written_settings_is_a_valid_module() {
    let existing = corpus("customized/hand-edited-outside-region-foreign-imports.nix");
    let out = write_managed(Some(&existing), "studio", "gnome", &ov(), &[]).unwrap();
    assert_parses(&out);
    assert_nix_valid(&out);
    // Les réglages à la main sont intacts.
    assert!(out.contains("environment.systemPackages = [ pkgs.htop ];"));
    assert!(out.contains("services.flatpak.enable = true;"));
    assert!(out.contains("imports = [ ./my-extra.nix ];"));
    let a = analyze(&out).unwrap();
    assert_eq!(a.style(), Style::Flat);
    assert!(
        !a.foreign_config,
        "aucun `config =` ne doit apparaître à côté d'autres réglages"
    );
}

#[test]
fn the_flat_form_has_no_optional_attrs_guard_and_no_config() {
    let existing = corpus("customized/hand-edited-outside-region-foreign-imports.nix");
    let out = write_managed(Some(&existing), "studio", "gnome", &ov(), &[]).unwrap();
    let region = glfos_nix::regions::body(&out, glfos_nix::regions::RegionKind::Managed).unwrap();
    assert!(!region.contains("config"));
    assert!(!region.contains("optionalAttrs"));
    assert!(region.contains("glf.profile = \"studio\";"));
}

#[test]
fn the_classic_form_is_kept_when_the_module_has_no_other_settings() {
    for text in [
        "{ lib, options, ... }:\n{\n}\n",
        "{ lib, options, ... }:\n{\n  imports = [ ./a.nix ];\n}\n",
    ] {
        let a = analyze(text).unwrap();
        assert_eq!(a.style(), Style::Classic, "{text}");
    }
    let out = write_managed(
        Some("{ lib, options, ... }:\n{\n}\n"),
        "mini",
        "gnome",
        &[],
        &[],
    )
    .unwrap();
    assert!(out.contains("config = lib.mkMerge ["));
    assert_nix_valid(&out);
}

#[test]
fn hand_settings_in_the_nested_form_are_also_detected() {
    // `services = { ... }` et `inherit` sont des réglages de l'utilisateur au même titre.
    for text in [
        "{ lib, options, ... }:\n{\n  services = { x.enable = true; };\n}\n",
        "{ lib, options, pkgs, ... }:\n{\n  inherit (pkgs) hello;\n}\n",
        "{ lib, options, ... }:\n{\n  \"quoted\".attr = 1;\n}\n",
    ] {
        let out = write_managed(Some(text), "mini", "gnome", &[], &[]).unwrap();
        assert_nix_valid(&out);
        assert!(!out.contains("config = lib.mkMerge"), "{text}\n{out}");
    }
}

#[test]
fn the_persistent_region_next_to_hand_settings_is_valid_too() {
    let existing = "{ lib, options, ... }:\n{\n  services.flatpak.enable = true;\n}\n";
    let mid = write_managed(Some(existing), "mini", "gnome", &[], &[]).unwrap();
    let body = persistent_body(Some((HOSTNAME_OPTION, "glf-host")), &Accounts::default()).unwrap();
    let out = write_persistent(&mid, Some(&body)).unwrap();
    assert_parses(&out);
    assert_nix_valid(&out);
    assert!(out.contains("services.flatpak.enable = true;"));
    // Les deux régions sont présentes et se relisent.
    assert_eq!(
        glfos_customized::state::region_hostname(&out).as_deref(),
        Some("glf-host")
    );
}

// ---------- 3. `config` défini à la main ----------

#[test]
fn a_module_that_defines_config_itself_is_refused() {
    for text in [
        "{ lib, ... }:\n{\n  config.services.x.enable = true;\n}\n",
        "{ lib, ... }:\n{\n  config = { services.x.enable = true; };\n}\n",
        "{ lib, ... }:\n{\n  config = lib.mkIf true { };\n  # >>> glf-customizer managed >>>\n  # <<< glf-customizer managed <<<\n}\n",
    ] {
        let input = ManagedInput {
            profile: "mini",
            desktop: "gnome",
            overrides: &[],
            advanced: &[],
        };
        assert_eq!(plan_managed(Some(text), &input), Err(EditError::ForeignConfig), "{text}");
        assert!(analyze(text).unwrap().foreign_config);
    }
}

#[test]
fn refusing_foreign_config_does_not_depend_on_the_region_being_present() {
    let text = "{ lib, ... }:\n{\n  config = { };\n}\n";
    assert_eq!(
        write_managed(Some(text), "mini", "gnome", &[], &[]),
        Err(EditError::ForeignConfig)
    );
}

#[test]
fn config_inside_a_region_is_not_foreign() {
    // glf-customizer écrit `config = lib.mkMerge [...]` lui-même, dans sa région.
    let text = "{ lib, options, ... }:\n{\n  # >>> glf-customizer managed >>>\n  config = lib.mkMerge [\n  ];\n  # <<< glf-customizer managed <<<\n}\n";
    assert!(!analyze(text).unwrap().foreign_config);
    assert!(write_managed(Some(text), "mini", "gnome", &[], &[]).is_ok());
}

#[test]
fn a_file_that_cannot_be_read_is_never_guessed() {
    for text in [
        "{ lib, ... }:\n{\n  a = ;\n}\n",
        "not a module at all (",
        "[ 1 2 3 ]",
        "{ lib, ... }: lib.mkIf true { }",
        "",
    ] {
        match write_managed(Some(text), "mini", "gnome", &[], &[]) {
            Err(EditError::NotRecognized(_)) => {}
            // Le module vide (fichier vide) peut être refusé ou traité comme absent, jamais deviné.
            Ok(out) if text.is_empty() => assert_parses(&out),
            other => panic!("{text:?} -> {other:?}"),
        }
    }
}

#[test]
fn foreign_imports_refuse_the_persistent_region_but_not_the_managed_one() {
    let existing = corpus("customized/hand-edited-outside-region-foreign-imports.nix");
    assert!(write_managed(Some(&existing), "mini", "gnome", &[], &[]).is_ok());
    let body = persistent_body(Some((HOSTNAME_OPTION, "glf-host")), &Accounts::default());
    assert_eq!(
        plan_persistent(Some(&existing), body.as_deref()),
        Err(EditError::ForeignImports)
    );
    // Rien à écrire : jamais une erreur.
    assert_eq!(plan_persistent(Some(&existing), None), Ok(None));
}

// ---------- 4. octets conservés (CRLF, pas de fin de ligne finale) ----------

const CRLF: &str = "{ lib, options, ... }:\r\n\r\n{\r\n  services.flatpak.enable = true;\r\n  # >>> glf-customizer managed >>>\r\n  glf.profile = \"mini\";\r\n  # <<< glf-customizer managed <<<\r\n  environment.etc.\"x\".text = \"a\";\r\n}";

#[test]
fn crlf_and_missing_final_newline_are_kept_outside_the_regions() {
    let out = write_managed(Some(CRLF), "studio", "gnome", &ov(), &[]).unwrap();
    assert_eq!(outside_regions(&out), outside_regions(CRLF));
    assert!(out.ends_with("}"), "pas de fin de ligne ajoutée : {out:?}");
    assert!(!out.ends_with("\n"));
    assert_nix_valid(&out);
}

#[test]
fn rewriting_a_crlf_file_without_change_gives_the_same_bytes_after_one_pass() {
    let once = write_managed(Some(CRLF), "studio", "gnome", &ov(), &[]).unwrap();
    let twice = write_managed(Some(&once), "studio", "gnome", &ov(), &[]).unwrap();
    assert_eq!(once.as_bytes(), twice.as_bytes());
}

#[test]
fn a_region_edit_touches_only_the_region_bytes() {
    // Edit::Region : le helper n'écrit que la région ; tout le reste est identique à l'octet.
    let input = ManagedInput {
        profile: "studio",
        desktop: "gnome",
        overrides: &[],
        advanced: &[],
    };
    let edit = plan_managed(Some(CRLF), &input).unwrap();
    let Edit::Region { region, .. } = &edit else {
        panic!("{edit:?}");
    };
    assert_eq!(*region, MANAGED_REGION);
    let out = edit.apply(Some(CRLF)).unwrap();
    assert_eq!(
        outside_regions(&out).as_bytes(),
        outside_regions(CRLF).as_bytes()
    );
}

#[test]
fn the_persistent_region_added_to_a_crlf_file_keeps_the_rest_unchanged() {
    let body = persistent_body(Some((HOSTNAME_OPTION, "glf-host")), &Accounts::default()).unwrap();
    let out = write_persistent(CRLF, Some(&body)).unwrap();
    assert_eq!(outside_regions(&out), outside_regions(CRLF));
    assert!(out.ends_with("}"));
    // Retirer la région persistante ne laisse aucun octet de plus ni de moins.
    let back = write_persistent(&out, None).unwrap();
    assert_eq!(back.as_bytes(), CRLF.as_bytes());
}

#[test]
fn a_persistent_region_edit_is_an_edit_region() {
    let body = persistent_body(Some((HOSTNAME_OPTION, "a")), &Accounts::default()).unwrap();
    let with = write_persistent(CRLF, Some(&body)).unwrap();
    let body2 = persistent_body(Some((HOSTNAME_OPTION, "b")), &Accounts::default()).unwrap();
    let edit = plan_persistent(Some(&with), Some(&body2)).unwrap().unwrap();
    assert!(matches!(edit, Edit::Region { region, .. } if region == PERSISTENT_REGION));
    let out = edit.apply(Some(&with)).unwrap();
    assert_eq!(
        outside_regions(&out).as_bytes(),
        outside_regions(&with).as_bytes()
    );
    assert_eq!(
        glfos_customized::state::region_hostname(&out).as_deref(),
        Some("b")
    );
}

#[test]
fn non_ascii_text_outside_the_regions_survives() {
    let text = "# Réglages de Zoé — été\n{ lib, options, ... }:\n{\n  # >>> glf-customizer managed >>>\n  # <<< glf-customizer managed <<<\n  environment.etc.\"motd\".text = \"Bienvenue à l'école\";\n}\n";
    let out = write_managed(Some(text), "mini", "gnome", &[], &[]).unwrap();
    assert_eq!(outside_regions(&out), outside_regions(text));
}

#[test]
fn every_corpus_customized_file_survives_a_rewrite_outside_its_regions() {
    for name in corpus_names("customized", "nix") {
        // 0.1 : l'en-tête gagne `options` à la mise à niveau (écart voulu, parité upgrade-from-0.1).
        if name.contains("0.1-flat") {
            continue;
        }
        let text = corpus(&format!("customized/{name}.nix"));
        let state = parse_customized(&text, None);
        let profile = state.profile.clone().unwrap_or_else(|| "mini".into());
        let desktop = state.desktop.clone().unwrap_or_else(|| "gnome".into());
        let overrides: Vec<(String, bool)> = state
            .overrides
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        match write_managed(Some(&text), &profile, &desktop, &overrides, &[]) {
            Ok(out) => {
                assert_eq!(
                    outside_regions(&out).trim_end(),
                    outside_regions(&text).trim_end(),
                    "{name}"
                );
                assert_parses(&out);
            }
            Err(EditError::DuplicateSetting(_)) if name == "no-markers" => {}
            Err(e) => panic!("{name}: {e}"),
        }
    }
}

#[test]
fn a_plain_attrset_module_gains_the_arguments_the_region_needs() {
    // Un module sans en-tête de fonction n'a ni `lib` ni `options` : la région écrite
    // les utilise (`lib.mkForce`, `options`), le fichier doit donc gagner un en-tête.
    let text = "{\n  services.flatpak.enable = true;\n}\n";
    let out = write_managed(Some(text), "mini", "gnome", &[], &[]).unwrap();
    assert_parses(&out);
    let uses_lib = out.contains("lib.");
    let has_args = out.trim_start().starts_with("{ ") && out.contains("}:");
    assert!(
        !uses_lib || has_args,
        "`lib` utilisé sans être déclaré :\n{out}"
    );
}
