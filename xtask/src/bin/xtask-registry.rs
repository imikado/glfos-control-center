//! `xtask` compilé avec le registre des panneaux : lit les descripteurs en
//! direct (`desktop`, `i18n`, `descriptors`). Utilisé par `xtask` et par
//! `package.nix`.

use std::path::Path;
use std::process::ExitCode;

use xtask::descriptors::Descriptor;

fn registered(_root: &Path) -> Result<Vec<Descriptor>, String> {
    glfos_registry::check_registry()?;
    Ok(glfos_registry::descriptors()
        .into_iter()
        .map(|d| Descriptor {
            id: d.id.to_owned(),
            title: d.title.to_owned(),
            icon_name: d.icon_name.to_owned(),
            group: d.group.as_str().to_owned(),
            keywords: d.keywords.iter().map(|k| (*k).to_owned()).collect(),
        })
        .collect())
}

fn main() -> ExitCode {
    xtask::main_with(&registered)
}
