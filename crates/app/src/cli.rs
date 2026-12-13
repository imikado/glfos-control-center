//! Options de la ligne de commande (spec §3.4, §8.2).

/// Options reconnues.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// `--panel <id>` : ouvre directement ce panneau (§3.4).
    pub panel: Option<String>,
    /// `--demo` : adaptateurs en mémoire, données factices, aucun accès au
    /// système (captures, QA ; §8.2).
    pub demo: bool,
    /// `--dry-run` : le helper fait tout sauf écrire et reconstruire (§5.2).
    pub dry_run: bool,
    /// `--version`.
    pub version: bool,
    /// `--help`.
    pub help: bool,
}

/// Erreur de la ligne de commande.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError(pub String);

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Texte de `--help`.
pub const USAGE: &str = "\
Usage: glfos-control-center [OPTIONS]

Options:
  --panel <id>   open the given panel (e.g. firewall)
  --demo         demonstration mode: fake data, no access to the system
  --dry-run      apply without writing nor rebuilding (privileged helper --dry-run)
  --version      print the version
  --help         print this help

Environment:
  GLFOS_CC_LOG   log filter (e.g. debug, glfos_control_center=trace)
  GLFOS_CC_ROOT  move /etc/nixos, /var/lib, /run under a test directory
  GLFOS_CC_DEMO  demonstration scenario, comma separated (see --demo)
";

/// Analyse les arguments (sans le nom du programme).
pub fn parse<I, S>(args: I) -> Result<Options, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let arg = arg.as_ref();
        match arg {
            "--demo" => options.demo = true,
            "--dry-run" => options.dry_run = true,
            "--version" => options.version = true,
            "--help" | "-h" => options.help = true,
            "--panel" => {
                let id = args
                    .next()
                    .ok_or_else(|| CliError("--panel needs a panel id".into()))?;
                options.panel = Some(id.as_ref().to_owned());
            }
            _ => {
                if let Some(id) = arg.strip_prefix("--panel=") {
                    options.panel = Some(id.to_owned());
                } else if !arg.starts_with('-') && options.panel.is_none() {
                    // `glfos-control-center firewall`, comme `gnome-control-center <panneau>`.
                    options.panel = Some(arg.to_owned());
                } else {
                    return Err(CliError(format!("unknown argument {arg:?}")));
                }
            }
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_options() {
        let o = parse(["--demo", "--panel", "firewall", "--dry-run"]).unwrap();
        assert_eq!(o.panel.as_deref(), Some("firewall"));
        assert!(o.demo && o.dry_run && !o.version);
        let o = parse(["--panel=disks"]).unwrap();
        assert_eq!(o.panel.as_deref(), Some("disks"));
        let o = parse(["network-shares"]).unwrap();
        assert_eq!(o.panel.as_deref(), Some("network-shares"));
        assert!(parse(Vec::<String>::new()).unwrap() == Options::default());
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(parse(["--panel"]).is_err());
        assert!(parse(["--frobnicate"]).is_err());
        assert!(parse(["a", "b"]).is_err());
    }
}
