//! `cargo xtask i18n` : `po/POTFILES` et `po/glfos-control-center.pot` à
//! partir des sources (§4.7, §8.4).
//!
//! Chaînes extraites :
//! - appels `gettext`, `ngettext`, `pgettext`, `npgettext` des sources Rust
//!   de `crates/` et `panels/` (fichiers listés dans `po/POTFILES`) ;
//! - fichiers de `data/` (`*.desktop.in`, `*.metainfo.xml.in`, `polkit/*.policy.in`),
//!   listés aussi dans `po/POTFILES` ;
//! - titres et mots-clés des descripteurs, et `.desktop` des panneaux
//!   générés (`cargo xtask desktop`) : ils ne sont pas dans `POTFILES`, car
//!   ce sont des données des descripteurs et non des appels gettext.
//!
//! Les traductions (`po/*.po`) appartiennent à IMPL-20 : cette commande ne
//! les modifie pas. `po/update-po.sh` les fusionne avec le nouveau `.pot`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::descriptors::Descriptor;
use crate::util::{read, rel, write, Result};

/// Domaine gettext unique (§8.4).
pub const DOMAIN: &str = "glfos-control-center";

/// Fonctions dont xgettext extrait les chaînes dans le Rust.
pub const RUST_KEYWORDS: &[&str] = &[
    "gettext",
    "ngettext:1,2",
    "pgettext:1c,2",
    "npgettext:1c,2,3",
];

const ISSUES: &str = "https://framagit.org/gaming-linux-fr/glf-os/glfos-control-center/-/issues";

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "target" && name != "tests" && !name.starts_with('.') {
                walk(&path, out);
            }
        } else {
            out.push(path);
        }
    }
}

/// Le fichier Rust appelle une fonction gettext.
fn calls_gettext(source: &str) -> bool {
    ["gettext(", "ngettext(", "pgettext(", "npgettext("]
        .iter()
        .any(|k| source.contains(k))
}

/// Contenu de `po/POTFILES` : sources Rust qui appellent gettext, puis
/// fichiers de données traduisibles, en chemins relatifs triés.
pub fn potfiles(root: &Path) -> Result<Vec<String>> {
    let mut files = Vec::new();
    for top in ["crates", "panels", "data"] {
        walk(&root.join(top), &mut files);
    }
    let mut rust = Vec::new();
    let mut data = Vec::new();
    for file in files {
        let r = rel(root, &file);
        let in_src = r.split('/').any(|c| c == "src");
        if r.ends_with(".rs") && in_src {
            if calls_gettext(&read(&file)?) {
                rust.push(r);
            }
        } else if r.starts_with("data/")
            && (r.ends_with(".desktop.in")
                || r.ends_with(".metainfo.xml.in")
                || r.ends_with(".policy.in"))
        {
            data.push(r);
        }
    }
    rust.sort();
    data.sort();
    rust.extend(data);
    Ok(rust)
}

/// Échappe une chaîne pour un fichier PO.
fn po_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

/// Entrées PO des titres et mots-clés des descripteurs.
pub fn descriptor_pot(descriptors: &[Descriptor]) -> String {
    let mut entries: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for d in descriptors {
        let at = format!("panels/{}/core/src/lib.rs", d.id);
        entries.entry(&d.title).or_default().push(at.clone());
        for k in &d.keywords {
            entries.entry(k).or_default().push(at.clone());
        }
    }
    let mut out = String::from(
        "msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\"Content-Transfer-Encoding: 8bit\\n\"\n",
    );
    for (msgid, mut refs) in entries {
        refs.sort();
        refs.dedup();
        let _ = write!(
            out,
            "\n#. Panel descriptor (title or search keyword)\n#: {}\nmsgid \"{}\"\nmsgstr \"\"\n",
            refs.join(" "),
            po_escape(msgid)
        );
    }
    out
}

fn run(cmd: &mut Command, what: &str) -> Result<()> {
    let out = cmd
        .output()
        .map_err(|e| format!("cannot run {what}: {e} (run inside `nix develop`)"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{what} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}

/// Version du workspace (`[workspace.package] version`).
fn version(root: &Path) -> String {
    read(&root.join("Cargo.toml"))
        .ok()
        .and_then(|t| {
            t.lines().find(|l| l.starts_with("version = ")).map(|l| {
                l.trim_start_matches("version = ")
                    .trim_matches('"')
                    .to_owned()
            })
        })
        .unwrap_or_else(|| "0".into())
}

/// Régénère `po/POTFILES` et `po/glfos-control-center.pot`.
pub fn generate(root: &Path, descriptors: &[Descriptor]) -> Result<Vec<String>> {
    let mut report = Vec::new();
    let files = potfiles(root)?;
    let mut text = String::from(
        "# Generated by `cargo xtask i18n`: do not edit.\n\
         # Sources with translatable strings (gettext calls, data files).\n",
    );
    for f in &files {
        let _ = writeln!(text, "{f}");
    }
    let potfiles_path = root.join("po/POTFILES");
    write(&potfiles_path, &text)?;
    report.push(rel(root, &potfiles_path));

    let work = root.join("target/xtask/i18n");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("cannot create {}: {e}", work.display()))?;

    let desktop_dir = work.join("desktop");
    crate::desktop::generate(root, descriptors, &desktop_dir)?;

    let version = version(root);
    let common = |out: &Path| -> Command {
        let mut cmd = Command::new("xgettext");
        cmd.current_dir(root).args([
            "--from-code=UTF-8",
            &format!("--package-name={DOMAIN}"),
            &format!("--package-version={version}"),
            &format!("--msgid-bugs-address={ISSUES}"),
            "--add-comments=TRANSLATORS",
            "--sort-by-file",
            "-o",
        ]);
        cmd.arg(out);
        cmd
    };
    let mut parts = Vec::new();

    let rust: Vec<&String> = files.iter().filter(|f| f.ends_with(".rs")).collect();
    if !rust.is_empty() {
        let out = work.join("rust.pot");
        let mut cmd = common(&out);
        cmd.args(["-L", "Rust", "-k"]);
        for k in RUST_KEYWORDS {
            cmd.arg(format!("--keyword={k}"));
        }
        cmd.args(&rust);
        run(&mut cmd, "xgettext (Rust)")?;
        parts.push(out);
    }

    // Fichiers de données, un par un : une règle ITS absente (polkit) ne
    // doit pas faire perdre les autres chaînes.
    let mut data: Vec<PathBuf> = files
        .iter()
        .filter(|f| !f.ends_with(".rs"))
        .map(PathBuf::from)
        .collect();
    let mut generated: Vec<PathBuf> = std::fs::read_dir(&desktop_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| PathBuf::from(rel(root, &e.path())))
        .collect();
    generated.sort();
    data.extend(generated);
    for (n, file) in data.iter().enumerate() {
        let out = work.join(format!("data-{n}.pot"));
        let mut cmd = common(&out);
        let name = file.to_string_lossy();
        if name.ends_with(".desktop.in") || name.ends_with(".desktop") {
            cmd.args(["-L", "Desktop"]);
        }
        // Les .in XML : xgettext choisit ses règles ITS d'après le nom sans
        // `.in` ; il faut une copie correctement nommée.
        let source = if name.ends_with(".xml.in") || name.ends_with(".policy.in") {
            let copy = work.join(
                file.file_name()
                    .map(|n| n.to_string_lossy().trim_end_matches(".in").to_owned())
                    .unwrap_or_default(),
            );
            std::fs::copy(root.join(file), &copy)
                .map_err(|e| format!("cannot copy {name}: {e}"))?;
            copy
        } else {
            file.clone()
        };
        cmd.arg(rel(root, &source));
        match run(&mut cmd, "xgettext") {
            Ok(()) if out.exists() => {
                // Références vers le vrai fichier, pas vers la copie.
                let text = read(&out)?.replace(&rel(root, &source), &rel(root, file));
                write(&out, &text)?;
                parts.push(out);
            }
            Ok(()) => {}
            Err(e) => report.push(format!(
                "warning: strings of {} not extracted: {e}\n  (polkit policies need \
                 GETTEXTDATADIRS=<polkit>/share/gettext)",
                rel(root, file)
            )),
        }
    }

    let descriptors_pot = work.join("descriptors.pot");
    write(&descriptors_pot, &descriptor_pot(descriptors))?;
    parts.push(descriptors_pot);

    let pot = root.join(format!("po/{DOMAIN}.pot"));
    let mut cmd = Command::new("msgcat");
    cmd.current_dir(root)
        .args(["--use-first", "--sort-by-file", "-o"])
        .arg(&pot)
        .args(&parts);
    run(&mut cmd, "msgcat")?;
    report.push(rel(root, &pot));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_entries_are_escaped_and_merged() {
        let d = |id: &str, title: &str, kw: &[&str]| Descriptor {
            id: id.into(),
            title: title.into(),
            icon_name: "i".into(),
            group: "system".into(),
            keywords: kw.iter().map(|s| (*s).to_owned()).collect(),
        };
        let pot = descriptor_pot(&[d("a", "Say \"hi\"", &["share"]), d("b", "B", &["share"])]);
        assert!(pot.contains("msgid \"Say \\\"hi\\\"\""));
        assert!(
            pot.contains("#: panels/a/core/src/lib.rs panels/b/core/src/lib.rs\nmsgid \"share\"")
        );
    }

    #[test]
    fn gettext_calls_are_detected() {
        assert!(calls_gettext("let t = gettext(\"x\");"));
        assert!(calls_gettext("ngettext(\"a\", \"b\", n)"));
        assert!(!calls_gettext("let x = 1;"));
    }
}
