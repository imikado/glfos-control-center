//! Évaluation et mise en forme Nix (ports [`NixEvaluator`] et
//! [`NixFormatter`], spec §4.5, §5.8, §8.7).
//!
//! Programmes appelés par leur **chemin absolu fixé à la compilation**
//! ([`Tools`]), sans shell, avec un délai maximal :
//!
//! | Méthode | Commande | Délai par défaut |
//! |---|---|---|
//! | `parse_check` | `nix-instantiate --parse -` (source sur stdin) | 30 s |
//! | `eval_json` | `nix eval --json --impure --expr <expr>` | 2 min |
//! | `toplevel_drv_path` | `nix eval --raw --no-write-lock-file path:<dir>#nixosConfigurations."<cfg>".config.system.build.toplevel.drvPath` | 20 min |
//! | `format` | `nixfmt` (source sur stdin) | 30 s |
//!
//! Les fonctionnalités `nix-command` et `flakes` sont activées par argument
//! (`--extra-experimental-features`), sans dépendre de `nix.conf`.
//!
//! **Bloquant** : à appeler hors du thread GTK (§7).

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use glfos_core::contract::{NixEvaluator, NixFormatter, PortError};

use crate::command::{command_error, is_executable, run, CommandSpec, Tools};

/// Taille maximale d'une expression passée en argument à `nix eval`
/// (`MAX_ARG_STRLEN` de Linux : 128 Kio par argument).
pub const MAX_EXPRESSION_BYTES: usize = 128 * 1024 - 1;

const EXPERIMENTAL: [&str; 2] = ["--extra-experimental-features", "nix-command flakes"];

/// Délais maximaux des commandes Nix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NixTimeouts {
    /// `nix-instantiate --parse`.
    pub parse: Duration,
    /// `nix eval --expr`.
    pub eval: Duration,
    /// Pré-évaluation de `toplevel.drvPath` (peut télécharger des entrées du flake).
    pub toplevel: Duration,
}

impl Default for NixTimeouts {
    fn default() -> Self {
        NixTimeouts {
            parse: Duration::from_secs(30),
            eval: Duration::from_secs(120),
            toplevel: Duration::from_secs(20 * 60),
        }
    }
}

/// Implémentation de [`NixEvaluator`] par la ligne de commande Nix.
#[derive(Debug, Clone)]
pub struct NixCli {
    tools: Tools,
    timeouts: NixTimeouts,
    env: Vec<(OsString, OsString)>,
}

impl Default for NixCli {
    fn default() -> Self {
        NixCli::new()
    }
}

impl NixCli {
    /// Outils fixés à la compilation, délais par défaut.
    pub fn new() -> Self {
        NixCli::with_tools(Tools::from_build())
    }

    /// Outils donnés (tests).
    pub fn with_tools(tools: Tools) -> Self {
        NixCli {
            tools,
            timeouts: NixTimeouts::default(),
            env: Vec::new(),
        }
    }

    /// Délais.
    pub fn timeouts(mut self, timeouts: NixTimeouts) -> Self {
        self.timeouts = timeouts;
        self
    }

    /// Variable d'environnement ajoutée à chaque commande (ex. `NIX_PATH`
    /// dans le helper, dont l'environnement est minimal ; `XDG_CACHE_HOME`
    /// dans les tests).
    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Outils utilisés.
    pub fn tools(&self) -> &Tools {
        &self.tools
    }

    fn command(&self, program: &Path, timeout: Duration) -> CommandSpec {
        let mut spec = CommandSpec::new(program).timeout(Some(timeout));
        for (key, value) in &self.env {
            spec = spec.env(key, value);
        }
        spec
    }
}

/// Nom d'une configuration NixOS acceptable dans un chemin d'attribut
/// (`[A-Za-z0-9._-]+`, ex. `GLF-OS`).
fn valid_configuration(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Référence de flake `path:<dir>` : chemin absolu, sans caractère qui
/// changerait le sens de la référence (`#`, `?`) ni caractère de contrôle.
fn flake_reference(dir: &Path) -> Result<String, PortError> {
    let text = dir.to_str().ok_or_else(|| PortError::Io {
        path: dir.to_path_buf(),
        message: "flake directory is not valid UTF-8".into(),
    })?;
    if !dir.is_absolute()
        || text
            .chars()
            .any(|c| matches!(c, '#' | '?') || c.is_control())
    {
        return Err(PortError::Io {
            path: dir.to_path_buf(),
            message: "flake directory must be an absolute path without '#' or '?'".into(),
        });
    }
    Ok(format!("path:{text}"))
}

impl NixEvaluator for NixCli {
    fn parse_check(&self, source: &str) -> Result<(), PortError> {
        let spec = self
            .command(&self.tools.nix_instantiate, self.timeouts.parse)
            .args(["--parse", "-"])
            .stdin_bytes(source.as_bytes());
        let output = run(spec)?;
        if output.success() {
            Ok(())
        } else {
            Err(PortError::Parse {
                what: "Nix source".into(),
                message: output.stderr_tail(),
            })
        }
    }

    fn eval_json(&self, expression: &str) -> Result<serde_json::Value, PortError> {
        if expression.len() > MAX_EXPRESSION_BYTES {
            return Err(PortError::Other(format!(
                "Nix expression too long ({} bytes, at most {MAX_EXPRESSION_BYTES})",
                expression.len()
            )));
        }
        let spec = self
            .command(&self.tools.nix, self.timeouts.eval)
            .args(EXPERIMENTAL)
            .args(["eval", "--json", "--impure", "--expr"])
            .arg(expression);
        let output = run(spec)?;
        if !output.success() {
            return Err(command_error(&self.tools.nix, &output));
        }
        serde_json::from_slice(&output.stdout).map_err(|e| PortError::Parse {
            what: "nix eval --json output".into(),
            message: e.to_string(),
        })
    }

    fn toplevel_drv_path(
        &self,
        flake_dir: &Path,
        configuration: &str,
    ) -> Result<String, PortError> {
        if !valid_configuration(configuration) {
            return Err(PortError::Other(format!(
                "invalid NixOS configuration name {configuration:?}"
            )));
        }
        let installable = format!(
            "{}#nixosConfigurations.\"{configuration}\".config.system.build.toplevel.drvPath",
            flake_reference(flake_dir)?
        );
        let spec = self
            .command(&self.tools.nix, self.timeouts.toplevel)
            .args(EXPERIMENTAL)
            .args(["eval", "--raw", "--no-write-lock-file"])
            .arg(installable);
        let output = run(spec)?;
        if !output.success() {
            return Err(command_error(&self.tools.nix, &output));
        }
        let drv = output.stdout_text().trim().to_owned();
        if drv.starts_with('/') && drv.ends_with(".drv") && !drv.contains('\n') {
            Ok(drv)
        } else {
            Err(PortError::Parse {
                what: "toplevel.drvPath".into(),
                message: format!("unexpected output {drv:?}"),
            })
        }
    }
}

/// Implémentation de [`NixFormatter`] par `nixfmt` (facultatif, §8.7).
#[derive(Debug, Clone)]
pub struct Nixfmt {
    program: std::path::PathBuf,
    timeout: Duration,
}

impl Default for Nixfmt {
    fn default() -> Self {
        Nixfmt::new()
    }
}

impl Nixfmt {
    /// `nixfmt` fixé à la compilation (ou repli de développement).
    pub fn new() -> Self {
        Nixfmt::with_program(Tools::from_build().nixfmt)
    }

    /// Programme donné (tests).
    pub fn with_program(program: impl Into<std::path::PathBuf>) -> Self {
        Nixfmt {
            program: program.into(),
            timeout: Duration::from_secs(30),
        }
    }
}

impl NixFormatter for Nixfmt {
    fn is_available(&self) -> bool {
        is_executable(&self.program)
    }

    fn format(&self, source: &str) -> Result<String, PortError> {
        if !self.is_available() {
            return Err(PortError::Unavailable(self.program.display().to_string()));
        }
        let spec = CommandSpec::new(&self.program)
            .timeout(Some(self.timeout))
            .stdin_bytes(source.as_bytes());
        let output = run(spec)?;
        if !output.success() {
            return Err(PortError::Parse {
                what: "nixfmt".into(),
                message: output.stderr_tail(),
            });
        }
        String::from_utf8(output.stdout).map_err(|_| PortError::Parse {
            what: "nixfmt output".into(),
            message: "not valid UTF-8".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Programme du PATH de test (`nix develop`), ou absent.
    fn which(name: &str) -> Option<PathBuf> {
        std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|dir| dir.join(name))
                .find(|p| is_executable(p))
        })
    }

    /// Nix réel s'il est installé ET utilisable (machine de développement,
    /// `nix develop`) ; les tests qui en dépendent sont sautés sinon.
    /// Dans le bac à sable de `nix build`, le binaire existe (chemin fixé à la
    /// compilation) mais ne peut pas créer /nix/var/nix/profiles ni écrire
    /// dans le store (BUG-INTEG-00-001) : on sonde donc par une évaluation
    /// triviale, et on saute explicitement si elle échoue.
    fn real_nix(cache: &Path) -> Option<NixCli> {
        let tools = Tools::from_build();
        let nix = which("nix").unwrap_or(tools.nix.clone());
        let nix_instantiate = which("nix-instantiate").unwrap_or(tools.nix_instantiate.clone());
        if !is_executable(&nix) || !is_executable(&nix_instantiate) {
            eprintln!("nix absent : test sauté");
            return None;
        }
        let cli = NixCli::with_tools(Tools {
            nix,
            nix_instantiate,
            nixfmt: tools.nixfmt,
        })
        // Aucun cache écrit dans le $HOME de l'utilisateur.
        .env("XDG_CACHE_HOME", cache)
        .env("NIX_CONFIG", "warn-dirty = false");
        // Sonde : le seul critère de saut est l'échec de cette évaluation
        // triviale ; les assertions des tests restent intactes.
        if let Err(err) = cli.eval_json("1").and(cli.parse_check("{ }")) {
            eprintln!("nix inutilisable (bac à sable de build ?) : test sauté ({err:?})");
            return None;
        }
        Some(cli)
    }

    #[test]
    fn configuration_names_and_flake_refs_are_checked() {
        assert!(valid_configuration("GLF-OS"));
        assert!(valid_configuration("my_host.lan"));
        assert!(!valid_configuration(""));
        assert!(!valid_configuration("a\"b"));
        assert!(!valid_configuration("${x}"));
        assert_eq!(flake_reference(Path::new("/tmp/x")).unwrap(), "path:/tmp/x");
        assert!(flake_reference(Path::new("relative")).is_err());
        assert!(flake_reference(Path::new("/tmp/a#b")).is_err());
        assert!(flake_reference(Path::new("/tmp/a?rev=1")).is_err());

        let cli = NixCli::with_tools(Tools {
            nix: "/nonexistent/nix".into(),
            nix_instantiate: "/nonexistent/nix-instantiate".into(),
            nixfmt: "/nonexistent/nixfmt".into(),
        });
        assert!(cli.toplevel_drv_path(Path::new("/tmp"), "a\"b").is_err());
        assert!(matches!(
            cli.parse_check("{ }"),
            Err(PortError::Unavailable(_))
        ));
        let long = "1".repeat(MAX_EXPRESSION_BYTES + 1);
        assert!(cli.eval_json(&long).is_err());
    }

    #[test]
    fn parse_check_with_real_nix() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(cli) = real_nix(tmp.path()) else {
            return;
        };
        cli.parse_check("{ pkgs, ... }: { networking.firewall.enable = true; }")
            .unwrap();
        let err = cli.parse_check("{ a = ; }").unwrap_err();
        assert!(matches!(err, PortError::Parse { .. }), "{err:?}");
    }

    #[test]
    fn eval_json_with_real_nix() {
        let tmp = tempfile::tempdir().unwrap();
        let Some(cli) = real_nix(tmp.path()) else {
            return;
        };
        let value = cli.eval_json(r#"{ a = 1 + 1; b = [ "x" ]; }"#).unwrap();
        assert_eq!(value, serde_json::json!({"a": 2, "b": ["x"]}));
        assert!(cli.eval_json("throw \"boom\"").is_err());
    }

    /// Faux `nix` : enregistre ses arguments et renvoie `output` (la vraie
    /// pré-évaluation copierait le flake dans le store : réservée à la VM).
    fn fake_nix(dir: &Path, output: &str, code: i32) -> NixCli {
        use std::os::unix::fs::PermissionsExt;
        let sh = which("sh").unwrap();
        let nix = dir.join("nix");
        std::fs::write(
            &nix,
            format!(
                "#!{}\nfor a in \"$@\"; do echo \"$a\"; done > {}/args.txt\nprintf '%s' '{output}'\nexit {code}\n",
                sh.display(),
                dir.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&nix, std::fs::Permissions::from_mode(0o755)).unwrap();
        NixCli::with_tools(Tools {
            nix,
            nix_instantiate: "/nonexistent".into(),
            nixfmt: "/nonexistent".into(),
        })
    }

    #[test]
    fn toplevel_drv_path_arguments_and_output() {
        let tmp = tempfile::tempdir().unwrap();
        let cli = fake_nix(tmp.path(), "/nix/store/abc-nixos-system-x.drv", 0);
        let flake = tmp.path().join("etc-nixos");
        let drv = cli.toplevel_drv_path(&flake, "GLF-OS").unwrap();
        assert_eq!(drv, "/nix/store/abc-nixos-system-x.drv");
        let args = std::fs::read_to_string(tmp.path().join("args.txt")).unwrap();
        let args: Vec<&str> = args.lines().collect();
        assert_eq!(
            args,
            [
                "--extra-experimental-features",
                "nix-command flakes",
                "eval",
                "--raw",
                "--no-write-lock-file",
                &format!(
                    "path:{}#nixosConfigurations.\"GLF-OS\".config.system.build.toplevel.drvPath",
                    flake.display()
                ),
            ]
        );

        let garbage = fake_nix(tmp.path(), "warning: something", 0);
        assert!(matches!(
            garbage.toplevel_drv_path(&flake, "GLF-OS"),
            Err(PortError::Parse { .. })
        ));
        let failing = fake_nix(tmp.path(), "", 1);
        assert!(matches!(
            failing.toplevel_drv_path(&flake, "GLF-OS"),
            Err(PortError::Command { .. })
        ));
    }

    #[test]
    fn nixfmt_is_optional() {
        let missing = Nixfmt::with_program("/nonexistent/nixfmt");
        assert!(!missing.is_available());
        assert!(matches!(
            missing.format("{}"),
            Err(PortError::Unavailable(_))
        ));
        let Some(program) = which("nixfmt") else {
            return;
        };
        let nixfmt = Nixfmt::with_program(program);
        assert!(nixfmt.is_available());
        let formatted = nixfmt.format("{a=1;}").unwrap();
        assert!(formatted.contains("a = 1;"), "{formatted}");
        assert!(nixfmt.format("{ a = ; }").is_err());
    }
}
