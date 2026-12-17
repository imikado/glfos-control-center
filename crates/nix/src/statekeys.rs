//! Édition par clés de `glf-customizer-state.nix` (`FileOp::EditKeys`,
//! REQ-IMPL-14-001).
//!
//! Le fichier est une donnée versionnée (`glf-customizer-state-v1`), sans
//! marqueurs : trois panneaux y écrivent chacun leurs clés. Ce module lit le
//! texte ligne à ligne comme `glfos_customized::state` (mêmes formes), ne
//! réécrit **que** la section visée et recopie le reste à l'identique. Une
//! section réécrite est rendue exactement comme `render_state`.
//!
//! Sections : premier niveau (`profile`, `desktop`), bloc `overrides`
//! (booléens), bloc `advanced` (textes ; la clé `mode` est un booléen).

use std::collections::BTreeMap;

use glfos_panel_api::{KeyValue, StateSection};

/// Format de l'état durable.
pub const STATE_FORMAT: &str = "glf-customizer-state-v1";
/// Clé booléenne du bloc `advanced` (la case du mode avancé).
pub const MODE_KEY: &str = "mode";

const HEADER: &str = "# Etat durable de GLF Customizer. Ce fichier n'est pas un module NixOS.";
const ROOT_KEYS: [&str; 2] = ["profile", "desktop"];
const MAX_KEY: usize = 256;

/// Valeur échappée d'une chaîne : `\`, `"` et `${`.
fn quote(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace("${", "\\${")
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
    (!escaped).then_some(out)
}

/// Clé entre guillemets à gauche du `=` et partie droite brute.
fn quoted_key(line: &str) -> Option<(&str, &str)> {
    let (lhs, rhs) = line.split_once('=')?;
    let key = lhs.trim().strip_prefix('"')?.strip_suffix('"')?;
    Some((key, rhs.trim().trim_end_matches(';').trim()))
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
}

fn valid_text(value: &str) -> bool {
    !value.chars().any(char::is_control)
}

/// Plage d'un bloc `<name> = {` … `};` (indices de lignes, inclus).
fn block_range(lines: &[String], name: &str) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| {
        let l = l.trim();
        l.starts_with(name) && l.ends_with('{')
    })?;
    let end = lines[start + 1..]
        .iter()
        .position(|l| l.trim() == "};")
        .map(|i| start + 1 + i)?;
    Some((start, end))
}

fn skeleton() -> Vec<String> {
    [
        HEADER,
        "{",
        &format!("  format = \"{STATE_FORMAT}\";"),
        "  overrides = {",
        "  };",
        "}",
    ]
    .iter()
    .map(|l| (*l).to_owned())
    .collect()
}

/// Modifie des clés d'une section ; voir `NixEditor::edit_keys`.
pub fn edit_keys(
    source: &str,
    section: StateSection,
    set: &BTreeMap<String, KeyValue>,
    remove: &[String],
) -> Result<String, String> {
    for key in remove.iter().chain(set.keys()) {
        if !valid_key(key) {
            return Err(format!("invalid key {key:?}"));
        }
    }
    let mut lines: Vec<String> = if source.trim().is_empty() {
        skeleton()
    } else {
        source.lines().map(str::to_owned).collect()
    };
    let format = lines
        .iter()
        .map(|l| l.trim())
        .find(|l| l.starts_with("format"))
        .ok_or("format missing in glf-customizer-state.nix")?;
    match quoted_value(format) {
        None => return Err("invalid format in glf-customizer-state.nix".into()),
        Some(f) if f != STATE_FORMAT => {
            return Err(format!(
                "unsupported state format ({f}); the file is kept unchanged"
            ))
        }
        Some(_) => {}
    }
    if lines.last().map(|l| l.trim()) != Some("}") {
        return Err("the state file does not end with a closing brace".into());
    }
    if !set.is_empty() || !remove.is_empty() {
        match section {
            StateSection::Root => edit_root(&mut lines, set, remove)?,
            StateSection::Overrides => edit_overrides(&mut lines, set, remove)?,
            StateSection::Advanced => edit_advanced(&mut lines, set, remove)?,
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    Ok(out)
}

fn is_root_line(line: &str, key: &str) -> bool {
    line.trim()
        .strip_prefix(key)
        .is_some_and(|rest| rest.trim_start().starts_with('='))
}

/// Indice de la ligne du premier niveau pour `key`, hors blocs.
fn root_line(lines: &[String], key: &str) -> Option<usize> {
    let blocks: Vec<(usize, usize)> = ["overrides", "advanced"]
        .iter()
        .filter_map(|b| block_range(lines, b))
        .collect();
    lines.iter().enumerate().find_map(|(i, l)| {
        (is_root_line(l, key) && !blocks.iter().any(|(s, e)| (*s..=*e).contains(&i))).then_some(i)
    })
}

fn edit_root(
    lines: &mut Vec<String>,
    set: &BTreeMap<String, KeyValue>,
    remove: &[String],
) -> Result<(), String> {
    for key in remove.iter().chain(set.keys()) {
        if !ROOT_KEYS.contains(&key.as_str()) {
            return Err(format!("{key:?} is not a root key (profile, desktop)"));
        }
    }
    for key in remove {
        if let Some(i) = root_line(lines, key) {
            lines.remove(i);
        }
    }
    for key in ROOT_KEYS {
        let Some(value) = set.get(key) else { continue };
        let KeyValue::Text(value) = value else {
            return Err(format!("{key}: a text value is required"));
        };
        if !valid_text(value) {
            return Err(format!("{key}: control characters are not allowed"));
        }
        let line = format!("  {key} = \"{}\";", quote(value));
        if let Some(i) = root_line(lines, key) {
            lines[i] = line;
        } else {
            // profile, puis desktop, juste après `format` (ordre de render_state).
            let after = match key {
                "desktop" => root_line(lines, "profile"),
                _ => None,
            }
            .or_else(|| root_line(lines, "format"))
            .ok_or("format missing in glf-customizer-state.nix")?;
            lines.insert(after + 1, line);
        }
    }
    Ok(())
}

/// Insère un bloc avant `advanced` si elle existe et `before_advanced`, sinon
/// avant la dernière accolade.
fn insert_block(lines: &mut Vec<String>, block: Vec<String>, before_advanced: bool) {
    let at = before_advanced
        .then(|| block_range(lines, "advanced").map(|(s, _)| s))
        .flatten()
        .unwrap_or(lines.len() - 1);
    lines.splice(at..at, block);
}

fn replace_block(
    lines: &mut Vec<String>,
    name: &str,
    new: Vec<String>,
    before_advanced: bool,
) -> Result<(), String> {
    match block_range(lines, name) {
        Some((s, e)) => {
            lines.splice(s..=e, new);
        }
        None if lines.iter().any(|l| {
            let l = l.trim();
            l.starts_with(name) && !is_root_line(l, "format")
        }) =>
        {
            return Err(format!("the {name} block is not in a supported form"));
        }
        None => insert_block(lines, new, before_advanced),
    }
    Ok(())
}

fn unreadable(section: &str, line: &str) -> String {
    format!(
        "the {section} block contains a line that is not understood ({:?}); the file is kept unchanged",
        line.trim()
    )
}

/// Une ligne non vide d'un bloc réécrit qui n'est pas de la forme `"clé" = …;`
/// serait perdue : le plan est refusé (plan.md, `edit_keys` : section illisible).
fn refuse_unknown(line: &str, section: &str) -> Result<(), String> {
    if line.trim().is_empty() {
        Ok(())
    } else {
        Err(unreadable(section, line))
    }
}

fn edit_overrides(
    lines: &mut Vec<String>,
    set: &BTreeMap<String, KeyValue>,
    remove: &[String],
) -> Result<(), String> {
    let mut map: BTreeMap<String, bool> = BTreeMap::new();
    if let Some((s, e)) = block_range(lines, "overrides") {
        for line in &lines[s + 1..e] {
            let Some((key, value)) = quoted_key(line.trim()) else {
                refuse_unknown(line, "overrides")?;
                continue;
            };
            let parsed = value
                .parse::<bool>()
                .map_err(|_| format!("invalid boolean for {key}: {value}"))?;
            map.insert(key.to_owned(), parsed);
        }
    }
    for key in remove {
        map.remove(key);
    }
    for (key, value) in set {
        let KeyValue::Bool(value) = value else {
            return Err(format!("{key}: a boolean value is required in overrides"));
        };
        map.insert(key.clone(), *value);
    }
    let mut block = vec!["  overrides = {".to_owned()];
    block.extend(
        map.iter()
            .map(|(k, v)| format!("    \"{}\" = {v};", quote(k))),
    );
    block.push("  };".to_owned());
    replace_block(lines, "overrides", block, true)
}

fn edit_advanced(
    lines: &mut Vec<String>,
    set: &BTreeMap<String, KeyValue>,
    remove: &[String],
) -> Result<(), String> {
    let mut mode: Option<bool> = None;
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    if let Some((s, e)) = block_range(lines, "advanced") {
        for line in &lines[s + 1..e] {
            let line = line.trim();
            let Some((key, raw)) = quoted_key(line) else {
                refuse_unknown(line, "advanced")?;
                continue;
            };
            if key == MODE_KEY {
                mode = Some(
                    raw.parse()
                        .map_err(|_| format!("invalid boolean for {key}: {raw}"))?,
                );
            } else if let Some(value) = quoted_value(line) {
                values.insert(key.to_owned(), value);
            } else {
                return Err(unreadable("advanced", line));
            }
        }
    }
    for key in remove {
        if key == MODE_KEY {
            mode = None;
        } else {
            values.remove(key);
        }
    }
    for (key, value) in set {
        match (key.as_str(), value) {
            (MODE_KEY, KeyValue::Bool(b)) => mode = Some(*b),
            (MODE_KEY, KeyValue::Text(_)) => {
                return Err(format!("{MODE_KEY}: a boolean value is required"))
            }
            (_, KeyValue::Text(t)) if valid_text(t) => {
                values.insert(key.clone(), t.clone());
            }
            (_, KeyValue::Text(_)) => {
                return Err(format!("{key}: control characters are not allowed"))
            }
            (_, KeyValue::Bool(_)) => {
                return Err(format!("{key}: a text value is required in advanced"))
            }
        }
    }
    if mode.is_none() && values.is_empty() {
        if let Some((s, e)) = block_range(lines, "advanced") {
            lines.drain(s..=e);
        }
        return Ok(());
    }
    let mut block = vec!["  advanced = {".to_owned()];
    if let Some(mode) = mode {
        block.push(format!("    \"{MODE_KEY}\" = {mode};"));
    }
    block.extend(
        values
            .iter()
            .map(|(k, v)| format!("    \"{}\" = \"{}\";", quote(k), quote(v))),
    );
    block.push("  };".to_owned());
    replace_block(lines, "advanced", block, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(v: &str) -> KeyValue {
        KeyValue::Text(v.to_owned())
    }

    fn set(pairs: &[(&str, KeyValue)]) -> BTreeMap<String, KeyValue> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }

    const FULL: &str = "# Etat durable de GLF Customizer. Ce fichier n'est pas un module NixOS.\n{\n  format = \"glf-customizer-state-v1\";\n  profile = \"studio\";\n  desktop = \"gnome\";\n  overrides = {\n    \"gaming.enable\" = true;\n  };\n  advanced = {\n    \"hostname\" = \"salon\";\n    \"accounts\" = \"ana\";\n  };\n}\n";

    fn run(
        source: &str,
        section: StateSection,
        s: &[(&str, KeyValue)],
        r: &[&str],
    ) -> Result<String, String> {
        let remove: Vec<String> = r.iter().map(|k| (*k).to_owned()).collect();
        edit_keys(source, section, &set(s), &remove)
    }

    #[test]
    fn absent_file_starts_empty_and_matches_the_canonical_form() {
        let out = run(
            "",
            StateSection::Advanced,
            &[("hostname", text("salon")), ("mode", KeyValue::Bool(true))],
            &[],
        )
        .unwrap();
        assert_eq!(
            out,
            "# Etat durable de GLF Customizer. Ce fichier n'est pas un module NixOS.\n{\n  format = \"glf-customizer-state-v1\";\n  overrides = {\n  };\n  advanced = {\n    \"mode\" = true;\n    \"hostname\" = \"salon\";\n  };\n}\n"
        );
        assert_eq!(
            run("", StateSection::Root, &[], &[]).unwrap(),
            "# Etat durable de GLF Customizer. Ce fichier n'est pas un module NixOS.\n{\n  format = \"glf-customizer-state-v1\";\n  overrides = {\n  };\n}\n"
        );
    }

    #[test]
    fn a_section_edit_keeps_the_other_sections() {
        let out = run(
            FULL,
            StateSection::Advanced,
            &[("hostname", text("bureau"))],
            &["accounts"],
        )
        .unwrap();
        assert_eq!(
            out,
            FULL.replace("\"salon\"", "\"bureau\"")
                .replace("    \"accounts\" = \"ana\";\n", "")
        );
        let out = run(
            FULL,
            StateSection::Overrides,
            &[("office.enable", KeyValue::Bool(false))],
            &["gaming.enable"],
        )
        .unwrap();
        assert_eq!(
            out,
            FULL.replace("\"gaming.enable\" = true", "\"office.enable\" = false")
        );
        let out = run(
            FULL,
            StateSection::Root,
            &[("desktop", text("plasma"))],
            &["profile"],
        )
        .unwrap();
        assert_eq!(
            out,
            FULL.replace("  profile = \"studio\";\n", "")
                .replace("gnome", "plasma")
        );
    }

    #[test]
    fn two_panels_edit_in_turn_without_overwriting_each_other() {
        let about = run(
            FULL,
            StateSection::Advanced,
            &[("hostname", text("a"))],
            &[],
        )
        .unwrap();
        let users = run(
            &about,
            StateSection::Advanced,
            &[("groups.ana", text("docker"))],
            &[],
        )
        .unwrap();
        let custom = run(&users, StateSection::Root, &[("profile", text("pro"))], &[]).unwrap();
        assert!(custom.contains("\"hostname\" = \"a\""));
        assert!(custom.contains("\"groups.ana\" = \"docker\""));
        assert!(custom.contains("\"accounts\" = \"ana\""));
        assert!(custom.contains("profile = \"pro\""));
        // Idempotent.
        assert_eq!(
            run(
                &custom,
                StateSection::Root,
                &[("profile", text("pro"))],
                &[]
            )
            .unwrap(),
            custom
        );
    }

    #[test]
    fn missing_sections_are_inserted_in_render_order() {
        let base = "{\n  format = \"glf-customizer-state-v1\";\n}\n";
        let out = run(
            base,
            StateSection::Root,
            &[("desktop", text("gnome")), ("profile", text("p"))],
            &[],
        )
        .unwrap();
        assert_eq!(
            out,
            "{\n  format = \"glf-customizer-state-v1\";\n  profile = \"p\";\n  desktop = \"gnome\";\n}\n"
        );
        let out = run(&out, StateSection::Advanced, &[("a", text("b"))], &[]).unwrap();
        let out = run(
            &out,
            StateSection::Overrides,
            &[("x.enable", KeyValue::Bool(true))],
            &[],
        )
        .unwrap();
        assert!(out.find("overrides").unwrap() < out.find("advanced").unwrap());
        // Retirer la dernière clé retire le bloc advanced.
        let out = run(&out, StateSection::Advanced, &[], &["a"]).unwrap();
        assert!(!out.contains("advanced"));
    }

    #[test]
    fn values_are_escaped_and_read_back() {
        let out = run(
            FULL,
            StateSection::Advanced,
            &[("note", text("a \"b\" ${c} \\"))],
            &[],
        )
        .unwrap();
        assert!(out.contains(r#""note" = "a \"b\" \${c} \\";"#));
        let again = run(&out, StateSection::Advanced, &[("x", text("y"))], &[]).unwrap();
        assert!(again.contains(r#""note" = "a \"b\" \${c} \\";"#));
    }

    #[test]
    fn unknown_lines_are_never_dropped() {
        for (section, block) in [
            (StateSection::Advanced, "advanced"),
            (StateSection::Overrides, "overrides"),
        ] {
            for odd in [
                "    \"future\" = { nested = 1; };",
                "    future = 1;",
                "    # note",
                "    \"n\" = 3;",
            ] {
                let src = FULL.replace(
                    &format!("  {block} = {{\n"),
                    &format!("  {block} = {{\n{odd}\n"),
                );
                let set: &[(&str, KeyValue)] = match section {
                    StateSection::Overrides => &[("a.b", KeyValue::Bool(true))],
                    _ => &[("a", text("b"))],
                };
                let err = run(&src, section, set, &[]).unwrap_err();
                assert!(
                    err.contains("not understood") || err.contains("invalid boolean"),
                    "{block} {odd}: {err}"
                );
            }
        }
        let bad = FULL.replace("\"hostname\" = \"salon\"", "\"mode\" = maybe");
        assert!(run(&bad, StateSection::Advanced, &[], &["x"]).is_err());
        // Éditer une autre section recopie toujours le bloc à l'identique.
        let odd = FULL.replace(
            "  advanced = {\n",
            "  advanced = {\n    \"f\" = { n = 1; };\n",
        );
        let out = run(&odd, StateSection::Root, &[("profile", text("p"))], &[]).unwrap();
        assert!(out.contains("\"f\" = { n = 1; };"));
    }

    #[test]
    fn refusals() {
        let err = |r: Result<String, String>| r.unwrap_err();
        assert!(
            err(run("{ profile = \"x\"; }", StateSection::Root, &[], &[]))
                .contains("format missing")
        );
        assert!(err(run(
            "{\n  format = \"glf-customizer-state-v2\";\n}\n",
            StateSection::Root,
            &[],
            &[]
        ))
        .contains("unsupported state format"));
        assert!(err(run(
            FULL,
            StateSection::Root,
            &[("hostname", text("x"))],
            &[]
        ))
        .contains("not a root key"));
        assert!(err(run(
            FULL,
            StateSection::Root,
            &[("profile", KeyValue::Bool(true))],
            &[]
        ))
        .contains("text value"));
        assert!(
            err(run(FULL, StateSection::Overrides, &[("a", text("x"))], &[])).contains("boolean")
        );
        assert!(err(run(
            FULL,
            StateSection::Advanced,
            &[("mode", text("x"))],
            &[]
        ))
        .contains("boolean"));
        assert!(err(run(
            FULL,
            StateSection::Advanced,
            &[("a", KeyValue::Bool(true))],
            &[]
        ))
        .contains("text value"));
        assert!(err(run(
            FULL,
            StateSection::Advanced,
            &[("bad key", text("x"))],
            &[]
        ))
        .contains("invalid key"));
        assert!(err(run(
            FULL,
            StateSection::Advanced,
            &[("a", text("x\ny"))],
            &[]
        ))
        .contains("control"));
        let bad = FULL.replace("\"gaming.enable\" = true", "\"gaming.enable\" = maybe");
        assert!(err(run(
            &bad,
            StateSection::Overrides,
            &[("a.b", KeyValue::Bool(true))],
            &[]
        ))
        .contains("invalid boolean"));
    }
}
