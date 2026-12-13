//! Constructeurs d'arborescences `/etc/nixos` (et des quelques fichiers
//! système lus par les panneaux) : installation fraîche, système avec les
//! anciennes applications, système déjà migré, fichiers modifiés à la main.
//!
//! Une [`NixosTree`] se pose dans un [`MemFs`] ([`NixosTree::install`]) ou sur
//! disque sous `GLFOS_CC_ROOT` ([`Sandbox`](crate::Sandbox)).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use glfos_core::SystemPaths;

use crate::corpus::{self, CorpusError};
use crate::doubles::MemFs;

/// `customConfig/default.nix`, relatif à `/etc/nixos`.
pub const DEFAULT_NIX: &str = "customConfig/default.nix";
/// `customConfig/GLF-Apps/default.nix`, relatif à `/etc/nixos`.
pub const GLF_APPS_INDEX: &str = "customConfig/GLF-Apps/default.nix";

/// Fichiers d'une installation fraîche de GLF OS (construits d'après le
/// corpus anonymisé, réduits à l'essentiel).
mod fresh {
    pub const FLAKE: &str = include_str!("tree/fresh/flake.nix");
    pub const CONFIGURATION: &str = include_str!("tree/fresh/configuration.nix");
    pub const HARDWARE: &str = include_str!("tree/fresh/hardware-configuration.nix");
    pub const CUSTOMIZED: &str = include_str!("tree/fresh/customized.nix");
    pub const DEFAULT: &str = include_str!("tree/fresh/customConfig-default.nix");
}

/// Arborescence de test : fichiers de `/etc/nixos` (chemins relatifs) et
/// fichiers système hors de `/etc/nixos` (chemins absolus, ex.
/// `/var/lib/glf-scx/config.toml`), déplacés sous la racine de test.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NixosTree {
    nixos: BTreeMap<String, Vec<u8>>,
    system: BTreeMap<PathBuf, Vec<u8>>,
}

impl NixosTree {
    /// Aucun fichier (même pas `/etc/nixos`).
    pub fn empty() -> Self {
        NixosTree::default()
    }

    /// Installation fraîche de GLF OS : `flake.nix` (schéma 2, attribut
    /// `"GLF-OS"`), `configuration.nix` qui importe `./customConfig`,
    /// `hardware-configuration.nix` (`/` et `/boot` seulement),
    /// `customized.nix` avec sa région gérée vide, `customConfig/default.nix`
    /// de l'installeur (sans `imports`). Aucune ancienne application, rien
    /// sous `GLF-Apps/`.
    pub fn fresh_install() -> Self {
        NixosTree::empty()
            .with_file("flake.nix", fresh::FLAKE)
            .with_file("configuration.nix", fresh::CONFIGURATION)
            .with_file("hardware-configuration.nix", fresh::HARDWARE)
            .with_file("customized.nix", fresh::CUSTOMIZED)
            .with_file(DEFAULT_NIX, fresh::DEFAULT)
    }

    /// Système déjà migré vers le Control Center : installation fraîche,
    /// `./GLF-Apps` importé par `customConfig/default.nix` et
    /// `GLF-Apps/default.nix` qui importe `modules` (chemins relatifs à
    /// `GLF-Apps/`, ex. `./firewall/firewall.nix`). Les fichiers des
    /// panneaux s'ajoutent avec [`NixosTree::with_file`].
    pub fn migrated(modules: &[&str]) -> Self {
        let tree = NixosTree::fresh_install();
        let default = glfos_nix::imports::ensure_glf_apps(fresh::DEFAULT)
            // Invariant : le fichier de l'installeur est une forme gérée
            // (vérifié par le test `migrated_tree_imports_glf_apps`).
            .unwrap_or_else(|e| panic!("installer default.nix not editable: {e}"));
        let index = glfos_nix::imports::render_index(modules)
            .unwrap_or_else(|e| panic!("invalid GLF-Apps module path in {modules:?}: {e}"));
        tree.with_file(DEFAULT_NIX, default)
            .with_file(GLF_APPS_INDEX, index)
    }

    /// Système où les cinq anciennes applications ont écrit leurs fichiers
    /// (corpus de TEST-00) :
    ///
    /// | Fichier | Corpus |
    /// |---|---|
    /// | `flake.nix` | `flake/glfos-schema2-main.nix` |
    /// | `configuration.nix` | `configuration/glfos-gnome-mini-nvidia-anon.nix` |
    /// | `hardware-configuration.nix` | `hardware-configuration/nix-disk-written-multiple-mounts.nix` |
    /// | `customized.nix` | `customized/glf-customizer-0.3-real-advanced.nix` |
    /// | `glf-customizer-state.nix` | `customizer-state/v1-real-advanced.nix` |
    /// | `customConfig/default.nix` | `customConfig-default/legacy-after-nfm-and-nix-samba.nix` |
    /// | `customConfig/firewall.nix` | `firewall/nfm-generated-custom-mixed.nix` |
    /// | `customConfig/samba.nix` | `samba/nix-samba-generated-remote-shares.nix` |
    /// | `customConfig/samba_setup.nix` | `samba/samba_setup.nix` |
    /// | `customConfig/samba-server.nix` | `samba/nix-samba-generated-server-dedicated-user.nix` |
    /// | `/var/lib/glf-scx/config.toml` | `scx/glf-scx-written-lavd-gaming.toml` |
    /// | `/etc/glf/customizer/catalog.json`, `advanced.json` | `customizer-catalog/` |
    pub fn with_legacy_apps() -> Result<Self, CorpusError> {
        let mut tree = NixosTree::empty();
        for (target, source) in [
            ("flake.nix", "flake/glfos-schema2-main.nix"),
            (
                "configuration.nix",
                "configuration/glfos-gnome-mini-nvidia-anon.nix",
            ),
            (
                "hardware-configuration.nix",
                "hardware-configuration/nix-disk-written-multiple-mounts.nix",
            ),
            (
                "customized.nix",
                "customized/glf-customizer-0.3-real-advanced.nix",
            ),
            (
                "glf-customizer-state.nix",
                "customizer-state/v1-real-advanced.nix",
            ),
            (
                DEFAULT_NIX,
                "customConfig-default/legacy-after-nfm-and-nix-samba.nix",
            ),
            (
                "customConfig/firewall.nix",
                "firewall/nfm-generated-custom-mixed.nix",
            ),
            (
                "customConfig/samba.nix",
                "samba/nix-samba-generated-remote-shares.nix",
            ),
            ("customConfig/samba_setup.nix", "samba/samba_setup.nix"),
            (
                "customConfig/samba-server.nix",
                "samba/nix-samba-generated-server-dedicated-user.nix",
            ),
        ] {
            tree = tree.with_file(target, corpus::read_bytes(source)?);
        }
        for (target, source) in [
            (
                "/var/lib/glf-scx/config.toml",
                "scx/glf-scx-written-lavd-gaming.toml",
            ),
            (
                "/etc/glf/customizer/catalog.json",
                "customizer-catalog/catalog.json",
            ),
            (
                "/etc/glf/customizer/advanced.json",
                "customizer-catalog/advanced.json",
            ),
        ] {
            tree = tree.with_system_file(target, corpus::read_bytes(source)?);
        }
        Ok(tree)
    }

    /// Ajoute ou remplace un fichier de `/etc/nixos` (chemin relatif).
    pub fn with_file(mut self, rel: &str, content: impl AsRef<[u8]>) -> Self {
        self.nixos.insert(
            rel.trim_start_matches('/').to_owned(),
            content.as_ref().to_vec(),
        );
        self
    }

    /// Ajoute un fichier du corpus à `rel` (ex. remplacer `customConfig/default.nix`
    /// par `customConfig-default/imports-computed.nix`).
    pub fn with_corpus_file(self, rel: &str, corpus_file: &str) -> Result<Self, CorpusError> {
        Ok(self.with_file(rel, corpus::read_bytes(corpus_file)?))
    }

    /// Ajoute un fichier système hors de `/etc/nixos` (chemin absolu, déplacé
    /// sous la racine de test).
    pub fn with_system_file(mut self, path: impl AsRef<Path>, content: impl AsRef<[u8]>) -> Self {
        self.system
            .insert(path.as_ref().to_path_buf(), content.as_ref().to_vec());
        self
    }

    /// Retire un fichier de `/etc/nixos`.
    pub fn without(mut self, rel: &str) -> Self {
        self.nixos.remove(rel);
        self
    }

    /// Modifie un fichier de `/etc/nixos` « à la main » (`edit` reçoit le
    /// texte actuel). Sans effet si le fichier n'existe pas.
    pub fn edited(mut self, rel: &str, edit: impl FnOnce(&str) -> String) -> Self {
        if let Some(content) = self.nixos.get_mut(rel) {
            let text = String::from_utf8_lossy(content).into_owned();
            *content = edit(&text).into_bytes();
        }
        self
    }

    /// Contenu d'un fichier de `/etc/nixos`.
    pub fn get(&self, rel: &str) -> Option<&[u8]> {
        self.nixos.get(rel).map(Vec::as_slice)
    }

    /// Contenu texte d'un fichier de `/etc/nixos`.
    pub fn get_str(&self, rel: &str) -> Option<String> {
        self.get(rel)
            .map(|b| String::from_utf8_lossy(b).into_owned())
    }

    /// Fichiers de `/etc/nixos` (relatifs).
    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.nixos
    }

    /// Fichiers système hors de `/etc/nixos` (absolus).
    pub fn system_files(&self) -> &BTreeMap<PathBuf, Vec<u8>> {
        &self.system
    }

    /// Pose l'arborescence dans `fs`, sous les chemins de `paths`.
    pub fn install(&self, fs: &MemFs, paths: &SystemPaths) {
        fs.insert_dir(&paths.etc_nixos);
        for (rel, content) in &self.nixos {
            fs.insert(paths.etc_nixos.join(rel), content);
        }
        for (path, content) in &self.system {
            fs.insert(paths.resolve(path), content);
        }
    }

    /// Nouveau [`MemFs`] qui contient l'arborescence.
    pub fn to_memfs(&self, paths: &SystemPaths) -> MemFs {
        let fs = MemFs::new();
        self.install(&fs, paths);
        fs
    }

    /// Écrit l'arborescence sur disque sous `paths` (racine de test).
    pub fn write_to(&self, paths: &SystemPaths) -> std::io::Result<()> {
        assert!(
            paths.is_sandboxed(),
            "refusing to write a test tree under the real root"
        );
        std::fs::create_dir_all(&paths.etc_nixos)?;
        let mut targets: Vec<(PathBuf, &Vec<u8>)> = self
            .nixos
            .iter()
            .map(|(rel, c)| (paths.etc_nixos.join(rel), c))
            .collect();
        targets.extend(self.system.iter().map(|(p, c)| (paths.resolve(p), c)));
        for (path, content) in targets {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, content)?;
        }
        Ok(())
    }

    /// Relit l'arborescence `/etc/nixos` d'un [`MemFs`] (après une application
    /// simulée, par exemple). Les fichiers système ne sont pas relus.
    pub fn capture(fs: &MemFs, paths: &SystemPaths) -> Self {
        NixosTree {
            nixos: fs.files_under(&paths.etc_nixos).into_iter().collect(),
            system: BTreeMap::new(),
        }
    }
}

/// Modifications « à la main » génériques d'un fichier Nix.
pub mod hand_edit {
    /// Commentaire ajouté en fin de fichier : modification qu'un lecteur par
    /// arbre syntaxique doit reconnaître (trivia), cas « `.nix` modifié et
    /// repris » de §4.5.
    pub const RECOGNIZED_COMMENT: &str = "# Edited by hand (panel contract suite)\n";

    /// Module valide mais hors de tout modèle de panneau : cas « `.nix`
    /// modifié non reconnu » de §4.5.
    pub const UNRECOGNIZED_MODULE: &str =
        "{ ... }:\n\n{\n  glfosContractSuite.unknownOption = \"not understood by any panel\";\n}\n";

    /// Ajoute [`RECOGNIZED_COMMENT`] en fin de fichier.
    pub fn add_comment(source: &str) -> String {
        let mut out = source.to_owned();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(RECOGNIZED_COMMENT);
        out
    }

    /// Remplace le fichier par [`UNRECOGNIZED_MODULE`].
    pub fn unrecognized(_: &str) -> String {
        UNRECOGNIZED_MODULE.to_owned()
    }

    /// Fichier tronqué au milieu (coupure pendant une écriture non atomique).
    pub fn truncated(source: &str) -> String {
        let mut cut = source.len() / 2;
        while !source.is_char_boundary(cut) {
            cut -= 1;
        }
        source[..cut].to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_install_is_valid_nix() {
        let tree = NixosTree::fresh_install();
        for (rel, content) in tree.files() {
            let text = String::from_utf8(content.clone()).unwrap();
            glfos_nix::validate::check_syntax(&text).unwrap_or_else(|e| panic!("{rel}: {e}"));
        }
        let default = tree.get_str(DEFAULT_NIX).unwrap();
        assert!(!glfos_nix::imports::has_glf_apps(&default).unwrap());
        assert!(tree.get("customConfig/GLF-Apps/default.nix").is_none());
        let flake = tree.get_str("flake.nix").unwrap();
        assert!(flake.starts_with("# GLF-FLAKE-SCHEMA: 2\n"));
        assert!(flake.contains("nixosConfigurations.\"GLF-OS\""));
    }

    #[test]
    fn migrated_tree_imports_glf_apps() {
        let tree = NixosTree::migrated(&["./demo/demo.nix"]);
        let default = tree.get_str(DEFAULT_NIX).unwrap();
        assert!(glfos_nix::imports::has_glf_apps(&default).unwrap());
        assert!(tree
            .get_str(GLF_APPS_INDEX)
            .unwrap()
            .contains("./demo/demo.nix"));
    }

    #[test]
    fn install_into_memfs_and_capture() {
        let paths = SystemPaths::under_root("/sandbox");
        let tree = NixosTree::fresh_install()
            .with_file("customConfig/firewall.nix", "{ }")
            .with_system_file("/var/lib/glf-scx/config.toml", "sched = \"lavd\"\n")
            .without("customized.nix")
            .edited("customConfig/firewall.nix", |s| format!("{s}\n"));
        let fs = tree.to_memfs(&paths);
        assert_eq!(
            fs.get_string("/sandbox/etc/nixos/customConfig/firewall.nix")
                .as_deref(),
            Some("{ }\n")
        );
        assert!(fs.get("/sandbox/var/lib/glf-scx/config.toml").is_some());
        assert!(fs.get("/sandbox/etc/nixos/customized.nix").is_none());
        let back = NixosTree::capture(&fs, &paths);
        assert_eq!(back.files(), tree.files());
    }

    #[test]
    fn write_to_disk() {
        let dir = tempfile::tempdir().unwrap();
        let paths = SystemPaths::under_root(dir.path());
        NixosTree::fresh_install()
            .with_system_file("/etc/passwd", "root:x:0:0::/root:/bin/sh\n")
            .write_to(&paths)
            .unwrap();
        assert!(paths.etc_nixos.join("flake.nix").is_file());
        assert!(paths.passwd.is_file());
    }

    #[test]
    #[should_panic(expected = "real root")]
    fn never_writes_under_the_real_root() {
        let _ = NixosTree::empty().write_to(&SystemPaths::system());
    }

    #[test]
    fn hand_edits() {
        let src = "{ ... }:\n{ }";
        let edited = hand_edit::add_comment(src);
        assert!(edited.ends_with(hand_edit::RECOGNIZED_COMMENT));
        glfos_nix::validate::check_syntax(&edited).unwrap();
        glfos_nix::validate::check_syntax(hand_edit::UNRECOGNIZED_MODULE).unwrap();
        assert_eq!(hand_edit::truncated("abcdé"), "abc");
        assert_eq!(hand_edit::unrecognized("x"), hand_edit::UNRECOGNIZED_MODULE);
    }

    #[test]
    fn legacy_apps_tree_from_corpus() {
        if corpus::require("legacy_apps_tree_from_corpus").is_none() {
            return;
        }
        let tree = NixosTree::with_legacy_apps().unwrap();
        let default = tree.get_str(DEFAULT_NIX).unwrap();
        let state = glfos_nix::imports::inspect(&default).unwrap();
        assert!(!state.glf_apps);
        assert!(state.legacy.iter().any(|i| i == "./firewall.nix"));
        assert!(tree.get("customConfig/samba-server.nix").is_some());
        assert!(tree
            .system_files()
            .contains_key(Path::new("/var/lib/glf-scx/config.toml")));
    }
}
