//! État de la personnalisation : lecture de la région gérée de `customized.nix`
//! et de l'état durable `glf-customizer-state.nix`, **octet pour octet
//! compatibles** avec glf-customizer (`infrastructure/state.rs`).
//!
//! - `customized.nix` : la région `glf-customizer managed` et la région
//!   `glf-customizer persistent` sont lues ligne à ligne ([`parse_customized`]) ;
//! - `glf-customizer-state.nix` n'est **pas** un module NixOS : une donnée
//!   versionnée ([`STATE_FORMAT`]), jamais importée, qui garde les applications
//!   inconnues d'un ancien GLF OS pour un retour arrière ([`parse_state`],
//!   [`render_state`]). Relire puis réécrire sans changement redonne les mêmes
//!   octets.

use std::collections::BTreeMap;

use glfos_nix::regions::RegionKind;

use crate::accounts::{self, Accounts};
use crate::advanced::{AdvancedCatalog, Selection, MODE_KEY};
use crate::catalog::Catalog;
use crate::writer::{self, AccountLine};

/// Format de l'état durable.
pub const STATE_FORMAT: &str = "glf-customizer-state-v1";
/// Option du nom de la machine, écrite par le Customizer.
pub const HOSTNAME_OPTION: &str = "networking.hostName";

/// État lu depuis `customized.nix` et `glf-customizer-state.nix`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct State {
    /// Profil forcé (`glf.profile`), s'il est présent.
    pub profile: Option<String>,
    /// Bureau forcé (`glf.environment.type`), s'il est présent.
    pub desktop: Option<String>,
    /// Surcharges `glf.features.<clé>` : la clé est le chemin sous
    /// `glf.features.`, ex. `gaming.enable` ou
    /// `communication.apps.discord.enable`.
    pub overrides: BTreeMap<String, bool>,
    /// Case et valeurs du mode avancé (bloc `advanced` de l'état durable, ou
    /// région lue avec le catalogue du mode avancé).
    pub advanced: Selection,
    /// Bloc `advanced` de l'état durable, recopié tel quel tant que
    /// l'application ne porte aucun choix avancé.
    pub advanced_block: Option<Vec<String>>,
    /// Comptes de la région ; après [`overlay`], seuls les comptes suivis
    /// dans l'état durable restent gérés.
    pub accounts: Accounts,
}

/// Erreur de lecture de l'état durable : le fichier est **préservé**, jamais
/// réécrit (retour arrière, format futur).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StateError {
    /// Pas de ligne `format`.
    #[error("format missing in glf-customizer-state.nix")]
    MissingFormat,
    /// Ligne `format` illisible.
    #[error("invalid format in glf-customizer-state.nix")]
    InvalidFormat,
    /// Format différent de [`STATE_FORMAT`] : écrit par une version future.
    #[error("unsupported state format ({0}); the file is kept unchanged")]
    UnsupportedFormat(String),
    /// Booléen invalide dans `overrides`.
    #[error("invalid boolean for {path}: {value}")]
    InvalidBoolean {
        /// Clé.
        path: String,
        /// Valeur lue.
        value: String,
    },
}

/// Reprend les valeurs de `newer` par-dessus `base` : les valeurs présentes
/// de `customized.nix` (réécrit par un ancien Customizer pendant un retour
/// arrière) gagnent, les absentes ne suppriment pas les clés plus récentes
/// de l'état durable.
pub fn overlay(base: &mut State, newer: State) {
    if newer.profile.is_some() {
        base.profile = newer.profile;
    }
    if newer.desktop.is_some() {
        base.desktop = newer.desktop;
    }
    base.overrides.extend(newer.overrides);
    if newer.advanced.mode.is_some() {
        base.advanced.mode = newer.advanced.mode;
    }
    base.advanced.values.extend(newer.advanced.values);
    base.accounts = Accounts::merge(&base.advanced.values, &newer.accounts);
}

/// Valeur échappée d'une chaîne de l'état durable : `\`, `"` et `${`.
fn quote(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace("${", "\\${")
}

/// Écrit l'état durable. Clés entre guillemets dans `advanced` : un ancien
/// Customizer ignore ces lignes.
pub fn render_state(state: &State) -> String {
    let mut out = format!(
        "# Etat durable de GLF Customizer. Ce fichier n'est pas un module NixOS.\n{{\n  format = \"{STATE_FORMAT}\";\n"
    );
    if let Some(profile) = &state.profile {
        out.push_str(&format!("  profile = \"{}\";\n", quote(profile)));
    }
    if let Some(desktop) = &state.desktop {
        out.push_str(&format!("  desktop = \"{}\";\n", quote(desktop)));
    }
    out.push_str("  overrides = {\n");
    for (path, value) in &state.overrides {
        out.push_str(&format!("    \"{}\" = {value};\n", quote(path)));
    }
    out.push_str("  };\n");
    let advanced = &state.advanced;
    if let Some(block) = &state.advanced_block {
        for line in block {
            out.push_str(line);
            out.push('\n');
        }
    } else if advanced.mode.is_some() || !advanced.values.is_empty() {
        out.push_str("  advanced = {\n");
        if let Some(mode) = advanced.mode {
            out.push_str(&format!("    \"{MODE_KEY}\" = {mode};\n"));
        }
        for (id, value) in &advanced.values {
            out.push_str(&format!("    \"{}\" = \"{}\";\n", quote(id), quote(value)));
        }
        out.push_str("  };\n");
    }
    out.push_str("}\n");
    out
}

fn parse_advanced_line(line: &str, selection: &mut Selection) {
    let Some((lhs, rhs)) = line.split_once('=') else {
        return;
    };
    let Some(key) = lhs
        .trim()
        .strip_prefix('"')
        .and_then(|k| k.strip_suffix('"'))
    else {
        return;
    };
    if key == MODE_KEY {
        selection.mode = rhs.trim().trim_end_matches(';').trim().parse().ok();
    } else if let Some(value) = quoted_value(line) {
        selection.values.insert(key.to_string(), value);
    }
}

/// Chaîne entre guillemets à droite du premier `=` (`a = "b";`).
fn quoted_value(line: &str) -> Option<String> {
    let (_, rhs) = line.split_once('=')?;
    let rhs = rhs.trim().trim_end_matches(';').trim();
    let inner = rhs.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else {
            out.push(ch);
        }
    }
    if escaped {
        return None;
    }
    Some(out)
}

/// Lit l'état durable (`glf-customizer-state.nix`).
pub fn parse_state(content: &str) -> Result<State, StateError> {
    let format_line = content
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("format"))
        .ok_or(StateError::MissingFormat)?;
    let format = quoted_value(format_line).ok_or(StateError::InvalidFormat)?;
    if format != STATE_FORMAT {
        return Err(StateError::UnsupportedFormat(format));
    }

    let mut state = State::default();
    let mut in_overrides = false;
    let mut advanced_block: Option<Vec<String>> = None;
    for raw in content.lines() {
        let line = raw.trim();
        if let Some(block) = advanced_block.as_mut() {
            block.push(raw.to_string());
            if line == "};" {
                state.advanced_block = advanced_block.take();
            } else {
                parse_advanced_line(line, &mut state.advanced);
            }
            continue;
        }
        if !in_overrides && line.starts_with("advanced") && line.ends_with('{') {
            advanced_block = Some(vec![raw.to_string()]);
            continue;
        }
        if line.starts_with("overrides") && line.ends_with('{') {
            in_overrides = true;
            continue;
        }
        if in_overrides && line == "};" {
            in_overrides = false;
            continue;
        }
        if in_overrides {
            let Some((lhs, rhs)) = line.split_once('=') else {
                continue;
            };
            let Some(path) = lhs
                .trim()
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
            else {
                continue;
            };
            let value = rhs.trim().trim_end_matches(';').trim();
            let parsed = value
                .parse::<bool>()
                .map_err(|_| StateError::InvalidBoolean {
                    path: path.to_owned(),
                    value: value.to_owned(),
                })?;
            state.overrides.insert(path.to_string(), parsed);
        } else if line.starts_with("profile") {
            state.profile = quoted_value(line);
        } else if line.starts_with("desktop") {
            state.desktop = quoted_value(line);
        }
    }
    Ok(state)
}

/// Changement apporté à l'état durable par **un** panneau : seules ses clés sont
/// touchées, celles des autres (nom de machine, comptes) sont gardées.
/// Voir `REQ-IMPL-14-001`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StatePatch {
    /// Nouveau profil.
    pub profile: Option<String>,
    /// Nouveau bureau.
    pub desktop: Option<String>,
    /// Surcharges `glf.features.*` : remplace toutes celles que le catalogue
    /// connaît, garde les autres (applications inconnues d'un ancien GLF OS).
    pub overrides: Option<Vec<(String, bool)>>,
    /// Bloc `advanced`.
    pub advanced: Option<AdvancedPatch>,
}

/// Changement du bloc `advanced`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AdvancedPatch {
    /// Case du mode avancé, si elle est connue.
    pub mode: Option<bool>,
    /// Clés retirées.
    pub remove: Vec<String>,
    /// Clés écrites.
    pub set: BTreeMap<String, String>,
}

impl StatePatch {
    /// Applique le changement. Un bloc `advanced` modifié est réécrit en
    /// entier (le bloc recopié tel quel ne l'est que sans choix avancé).
    pub fn apply(&self, state: &mut State, catalog: &Catalog) {
        if let Some(profile) = &self.profile {
            state.profile = Some(profile.clone());
        }
        if let Some(desktop) = &self.desktop {
            state.desktop = Some(desktop.clone());
        }
        if let Some(overrides) = &self.overrides {
            state
                .overrides
                .retain(|key, _| !catalog.knows_override(key));
            state.overrides.extend(overrides.iter().cloned());
        }
        if let Some(advanced) = &self.advanced {
            if advanced.mode.is_some() {
                state.advanced.mode = advanced.mode;
            }
            for key in &advanced.remove {
                state.advanced.values.remove(key);
            }
            state.advanced.values.extend(advanced.set.clone());
            state.advanced_block = None;
        }
    }
}

fn region_begins(line: &str) -> bool {
    line.contains(RegionKind::Managed.begin_needle())
        || line.contains(RegionKind::Persistent.begin_needle())
}

fn region_ends(line: &str) -> bool {
    line.contains(RegionKind::Managed.end_needle())
        || line.contains(RegionKind::Persistent.end_needle())
}

/// Nom de la machine écrit dans la seconde région (`networking.hostName =
/// lib.mkForce "<nom>";`), lu sans catalogue pour être recopié. Lu aussi
/// dans la région gérée, par tolérance.
pub fn region_hostname(content: &str) -> Option<String> {
    let mut in_region = false;
    for line in content.lines().map(str::trim) {
        if region_begins(line) {
            in_region = true;
        } else if region_ends(line) {
            in_region = false;
        } else if in_region {
            let value = line
                .strip_prefix(HOSTNAME_OPTION)
                .and_then(|rest| rest.strip_prefix(" = lib.mkForce \""))
                .and_then(|rest| rest.strip_suffix("\";"));
            if let Some(name) = value.filter(|v| accounts::is_hostname(v)) {
                return Some(name.to_string());
            }
        }
    }
    None
}

/// Analyse `customized.nix` et extrait les définitions de la région gérée et
/// de la région persistante. Tolère les lignes `lib.mkForce <bool>` comme
/// `<bool>`. Les lignes du mode avancé ne sont lues qu'avec son catalogue,
/// qui donne la porte et l'entrée de chaque option.
pub fn parse_customized(content: &str, advanced: Option<&AdvancedCatalog>) -> State {
    let mut state = State::default();
    let mut in_region = false;
    let gate = advanced.map(AdvancedCatalog::gate_path);

    for raw in content.lines() {
        let line = raw.trim();

        if region_begins(line) {
            in_region = true;
            continue;
        }
        if region_ends(line) {
            in_region = false;
            continue;
        }
        if !in_region || line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Lues sans catalogue : root les recopie même si l'entrée disparaît.
        match writer::parse_account_line(line) {
            Some(AccountLine::Managed(name, account)) => {
                state.accounts.managed.insert(name, account);
                continue;
            }
            Some(AccountLine::Groups(name, groups)) => {
                state.accounts.extra_groups.insert(name, groups);
                continue;
            }
            None => {}
        }

        let stmt = line.trim_end_matches(';').trim();
        let Some((lhs, rhs)) = stmt.split_once('=') else {
            continue;
        };
        let lhs = lhs.trim();
        let rhs = rhs.trim();
        let last = rhs.split_whitespace().last().unwrap_or(rhs);

        if gate.as_deref() == Some(lhs) {
            state.advanced.mode = last.parse().ok();
        } else if let Some(id) = advanced.and_then(|adv| adv.entry_for_option(lhs)) {
            state
                .advanced
                .values
                .insert(id.to_string(), last.trim_matches('"').to_string());
        } else if lhs == "glf.profile" {
            state.profile = Some(rhs.trim_matches('"').to_string());
        } else if lhs == "glf.environment.type" {
            // rhs peut être `lib.mkForce "gnome"` ou `"gnome"`.
            state.desktop = Some(last.trim_matches('"').to_string());
        } else if let Some(key) = lhs.strip_prefix("glf.features.") {
            if let Ok(b) = last.parse::<bool>() {
                state.overrides.insert(key.to_string(), b);
            }
        }
    }

    state
}

/// Première chaîne affectée à `key` (`key = "valeur";`) dans un fichier de
/// configuration (`configuration.nix`), hors commentaires. Sert à lire
/// l'édition (`glf.environment.edition`) et le bureau
/// (`glf.environment.type`) choisis à l'installation.
///
/// ```
/// use glfos_customized::state::configuration_value;
/// let text = "  # glf.environment.type = \"gnome\";\n  glf.environment.typeX = \"a\";\n  glf.environment.type = lib.mkDefault \"plasma\";\n";
/// assert_eq!(configuration_value(text, "glf.environment.type").as_deref(), Some("plasma"));
/// ```
pub fn configuration_value(content: &str, key: &str) -> Option<String> {
    for raw in content.lines() {
        let line = raw.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some(rest) = line.strip_prefix(key) else {
            continue;
        };
        // Écarte une clé plus longue partageant le préfixe (`typeFoo = ...`).
        if !rest.trim_start().starts_with('=') {
            continue;
        }
        if let Some(q1) = rest.find('"') {
            let after = &rest[q1 + 1..];
            if let Some(q2) = after.find('"') {
                let val = &after[..q2];
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

/// Shell graphique propre à chaque bureau du catalogue.
pub const DESKTOP_SHELLS: &[(&str, &str)] = &[("gnome", "gnome-shell"), ("plasma", "plasmashell")];

/// Bureau dont le shell est installé, d'après les fichiers présents de
/// `sw/bin` (le test d'existence est fait par l'appelant). Aucun ou
/// plusieurs : indécidable, `None`.
///
/// ```
/// use glfos_customized::state::detect_desktop;
/// assert_eq!(detect_desktop(|f| f == "plasmashell").as_deref(), Some("plasma"));
/// assert_eq!(detect_desktop(|_| true), None);
/// assert_eq!(detect_desktop(|_| false), None);
/// ```
pub fn detect_desktop(exists: impl Fn(&str) -> bool) -> Option<String> {
    let mut found = DESKTOP_SHELLS
        .iter()
        .filter(|(_, shell)| exists(shell))
        .map(|(desktop, _)| (*desktop).to_owned());
    let desktop = found.next()?;
    found.next().is_none().then_some(desktop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_state_round_trip_preserves_unknown_app() {
        let mut state = State {
            profile: Some("studio-pro".to_string()),
            desktop: Some("gnome".to_string()),
            ..State::default()
        };
        state.overrides.insert(
            "production-audiovisuelle.apps.davinci-resolve-studio.enable".to_string(),
            true,
        );
        let parsed = parse_state(&render_state(&state)).unwrap();
        assert_eq!(parsed.profile, state.profile);
        assert_eq!(parsed.desktop, state.desktop);
        assert_eq!(parsed.overrides, state.overrides);
    }

    /// `FileOp::EditKeys` (glfos-nix) et `StatePatch` + `render_state` donnent
    /// les mêmes octets : les deux ne doivent jamais diverger.
    #[test]
    fn edit_keys_matches_state_patch() {
        use glfos_panel_api::{KeyValue, StateSection};
        let mut state = State {
            profile: Some("studio".into()),
            desktop: Some("gnome".into()),
            ..State::default()
        };
        state.overrides.insert("gaming.enable".into(), true);
        state.advanced.values.insert("hostname".into(), "a".into());
        let before = render_state(&state);
        let catalog = Catalog::parse(r#"{"groups":{},"profiles":{}}"#).unwrap();

        let mut patched = parse_state(&before).unwrap();
        StatePatch {
            advanced: Some(AdvancedPatch {
                mode: Some(true),
                remove: vec!["hostname".into()],
                set: [
                    ("accounts".to_owned(), "ana,bob".to_owned()),
                    ("note".to_owned(), "a \"q\" ${x}".to_owned()),
                ]
                .into(),
            }),
            profile: Some("pro".into()),
            ..StatePatch::default()
        }
        .apply(&mut patched, &catalog);
        let expected = render_state(&patched);

        let edit = |source: &str, section, set: &[(&str, KeyValue)], remove: &[&str]| {
            glfos_nix::statekeys::edit_keys(
                source,
                section,
                &set.iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect(),
                &remove.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>(),
            )
            .unwrap()
        };
        let text = |v: &str| KeyValue::Text(v.to_owned());
        let step = edit(
            &before,
            StateSection::Root,
            &[("profile", text("pro"))],
            &[],
        );
        let got = edit(
            &step,
            StateSection::Advanced,
            &[
                ("mode", KeyValue::Bool(true)),
                ("accounts", text("ana,bob")),
                ("note", text("a \"q\" ${x}")),
            ],
            &["hostname"],
        );
        assert_eq!(got, expected);
        // Départ vide : même octets que l'état par défaut.
        assert_eq!(
            edit("", StateSection::Root, &[], &[]),
            render_state(&State::default())
        );
    }
    #[test]
    fn future_and_missing_formats_are_refused() {
        assert_eq!(
            parse_state("{\n  format = \"glf-customizer-state-v2\";\n}\n"),
            Err(StateError::UnsupportedFormat(
                "glf-customizer-state-v2".into()
            ))
        );
        assert_eq!(
            parse_state("{ profile = \"x\"; }"),
            Err(StateError::MissingFormat)
        );
        assert_eq!(
            parse_state("{\n  format = x;\n}"),
            Err(StateError::InvalidFormat)
        );
        assert!(matches!(
            parse_state("{\n format = \"glf-customizer-state-v1\";\n overrides = {\n \"a.enable\" = maybe;\n };\n}"),
            Err(StateError::InvalidBoolean { .. })
        ));
    }

    #[test]
    fn region_lines_are_read_with_or_without_mkforce() {
        let content = "{\n  # >>> glf-customizer managed >>>\n  glf.profile = \"studio\";\n  glf.environment.type = lib.mkForce \"plasma\";\n  glf.features.gaming.enable = lib.mkForce false;\n  glf.features.office.enable = true;\n  # <<< glf-customizer managed <<<\n  glf.profile = \"outside\";\n}\n";
        let state = parse_customized(content, None);
        assert_eq!(state.profile.as_deref(), Some("studio"));
        assert_eq!(state.desktop.as_deref(), Some("plasma"));
        assert!(!state.overrides["gaming.enable"]);
        assert!(state.overrides["office.enable"]);
    }

    #[test]
    fn configuration_values_and_desktop_detection() {
        let content = "  # glf.environment.type = \"gnome\";\n  glf.environment.type = \"plasma\";\n  glf.environment.edition = \"studio\";\n";
        assert_eq!(
            configuration_value(content, "glf.environment.type").as_deref(),
            Some("plasma")
        );
        assert_eq!(
            configuration_value(content, "glf.environment.edition").as_deref(),
            Some("studio")
        );
        assert_eq!(configuration_value(content, "glf.environment.nope"), None);
    }
}

#[cfg(test)]
mod patch_tests {
    use super::*;

    fn catalog() -> Catalog {
        Catalog::parse(r#"{"groups":{"gaming":{"label":"G","apps":{"steam":{"label":"S"}}}},"profiles":{"mini":[]}}"#).unwrap()
    }

    #[test]
    fn a_patch_touches_only_its_own_keys() {
        let mut state = parse_state(include_str!(
            "../../../tests/corpus/customizer-state/v1-advanced-accounts-hostname.nix"
        ))
        .unwrap();
        state.overrides.insert("future.apps.x.enable".into(), true);
        let patch = StatePatch {
            profile: Some("mini".into()),
            overrides: Some(vec![("gaming.apps.steam.enable".into(), true)]),
            advanced: Some(AdvancedPatch {
                mode: Some(true),
                remove: vec!["plymouth-theme".into()],
                set: [("update-level".to_owned(), "fast".to_owned())].into(),
            }),
            ..StatePatch::default()
        };
        patch.apply(&mut state, &catalog());
        assert_eq!(state.profile.as_deref(), Some("mini"));
        assert_eq!(state.desktop.as_deref(), Some("plasma"));
        // Connue du catalogue : remplacée ; inconnue : gardée.
        assert!(!state.overrides.contains_key("gaming.enable"));
        assert!(
            state.overrides["future.apps.x.enable"] && state.overrides["gaming.apps.steam.enable"]
        );
        // Les clés des autres panneaux sont intactes.
        assert_eq!(state.advanced.values["hostname"], "glf-laptop");
        assert_eq!(state.advanced.values["accounts"], "alice,bob");
        assert_eq!(state.advanced.values["update-level"], "fast");
        assert!(!state.advanced.values.contains_key("plymouth-theme"));
        assert_eq!(state.advanced.mode, Some(true));
    }
}
