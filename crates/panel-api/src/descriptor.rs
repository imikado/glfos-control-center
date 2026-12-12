//! Métadonnées statiques d'un panneau (spec §4.3, §4.7).

use crate::path::{NixosPath, NixosPathError};

/// Groupe de la barre latérale (spec §3.1, §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PanelGroup {
    /// « Système » : Personnalisation, Utilisateurs, À propos.
    System,
    /// « Réseau » : Pare-feu, Partages réseau.
    Network,
    /// « Matériel » : Disques, Processeur.
    Hardware,
}

impl PanelGroup {
    /// Identifiant stable du groupe (`system`, `network`, `hardware`), utilisé
    /// par `cargo xtask new-panel --group <groupe>` et les fichiers `.desktop`.
    pub fn as_str(self) -> &'static str {
        match self {
            PanelGroup::System => "system",
            PanelGroup::Network => "network",
            PanelGroup::Hardware => "hardware",
        }
    }
}

/// Métadonnées statiques d'un panneau : barre latérale, recherche, `.desktop`,
/// liste blanche des fichiers du helper (spec §4.3, §4.7 « Ce qui découle
/// automatiquement du registre »).
///
/// Déclarée en `static` dans la crate `core` du panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelDescriptor {
    /// Identifiant du panneau, `[a-z][a-z0-9-]*` : nom du dossier
    /// `customConfig/GLF-Apps/<id>/`, argument de `--panel <id>` (§3.4, §4.6).
    pub id: &'static str,
    /// Titre affiché : msgid gettext, en anglais (§8.4).
    pub title: &'static str,
    /// Nom d'icône (thème d'icônes, de préférence `-symbolic`).
    pub icon_name: &'static str,
    /// Groupe de la barre latérale.
    pub group: PanelGroup,
    /// Position dans le groupe (croissante).
    pub order: u16,
    /// Mots-clés de recherche : msgids gettext (§3.1).
    pub keywords: &'static [&'static str],
    /// Fichiers gérés sous `customConfig/GLF-Apps/<id>/` (§4.6), par exemple
    /// `["settings.json", "firewall.nix"]`. Ils forment la liste blanche du
    /// helper pour ce panneau (§5.2). Vide pour un panneau qui ne génère pas de
    /// Nix (Processeur) ou qui écrit ailleurs par régions (Personnalisation).
    pub managed_files: &'static [&'static str],
    /// Anciens fichiers que les migrations du panneau peuvent supprimer ou
    /// modifier, relatifs à `/etc/nixos` (ex. `customConfig/firewall.nix`,
    /// `hardware-configuration.nix` pour les blocs `fileSystems`). Le helper
    /// les ajoute à sa liste blanche **pour la migration seulement** (§4.6,
    /// §5.2) ; le retrait de leur import dans `customConfig/default.nix` est
    /// autorisé. Ajout au croquis de §4.3 : sans lui, le helper devrait
    /// connaître les anciens fichiers de chaque panneau (§4.7).
    pub legacy_files: &'static [&'static str],
    /// Version du format des fichiers générés (`settings.json`, `.nix`),
    /// incrémentée avec une [`Migration`](crate::Migration) (§4.7).
    pub data_version: u32,
}

/// Dossier réservé aux fichiers générés, relatif à `/etc/nixos` (§4.6).
pub const GLF_APPS_DIR: &str = "customConfig/GLF-Apps";

impl PanelDescriptor {
    /// Chemin relatif à `/etc/nixos` du dossier du panneau :
    /// `customConfig/GLF-Apps/<id>`.
    pub fn glf_apps_dir(&self) -> String {
        format!("{GLF_APPS_DIR}/{}", self.id)
    }

    /// Chemins relatifs à `/etc/nixos` de tous les fichiers gérés.
    pub fn managed_paths(&self) -> Result<Vec<NixosPath>, NixosPathError> {
        self.managed_files
            .iter()
            .map(|file| NixosPath::new(format!("{}/{file}", self.glf_apps_dir())))
            .collect()
    }

    /// Vérifie la cohérence du descripteur (utilisé par la suite de contrat
    /// de `panel-testkit`, spec §8.2) : identifiant, titre, icône non vides,
    /// fichiers gérés relatifs, sans `..` et sans doublon.
    pub fn check(&self) -> Result<(), String> {
        if !is_valid_panel_id(self.id) {
            return Err(format!(
                "invalid panel id {:?}: expected [a-z][a-z0-9-]*",
                self.id
            ));
        }
        if self.title.trim().is_empty() {
            return Err(format!("panel {}: empty title", self.id));
        }
        if self.icon_name.trim().is_empty() {
            return Err(format!("panel {}: empty icon name", self.id));
        }
        let mut seen = std::collections::BTreeSet::new();
        for file in self.managed_files {
            if file.is_empty() || file.starts_with('/') || file.split('/').any(|c| c == "..") {
                return Err(format!("panel {}: invalid managed file {file:?}", self.id));
            }
            if !seen.insert(*file) {
                return Err(format!(
                    "panel {}: duplicate managed file {file:?}",
                    self.id
                ));
            }
        }
        for file in self.legacy_files {
            NixosPath::new(*file).map_err(|e| format!("panel {}: {e}", self.id))?;
        }
        self.managed_paths().map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// `[a-z][a-z0-9-]*`, sans tiret final ni double tiret.
pub fn is_valid_panel_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some('a'..='z'))
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.ends_with('-')
        && !id.contains("--")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESC: PanelDescriptor = PanelDescriptor {
        id: "network-shares",
        title: "Network Shares",
        icon_name: "folder-remote-symbolic",
        group: PanelGroup::Network,
        order: 20,
        keywords: &["samba"],
        managed_files: &["settings.json", "samba.nix"],
        legacy_files: &["customConfig/samba.nix"],
        data_version: 1,
    };

    #[test]
    fn managed_paths_are_under_glf_apps() {
        let paths = DESC.managed_paths().unwrap();
        assert_eq!(
            paths[1].as_str(),
            "customConfig/GLF-Apps/network-shares/samba.nix"
        );
        assert!(DESC.check().is_ok());
    }

    #[test]
    fn rejects_bad_descriptors() {
        let bad_id = PanelDescriptor { id: "Bad", ..DESC };
        assert!(bad_id.check().is_err());
        let traversal = PanelDescriptor {
            managed_files: &["../x.nix"],
            ..DESC
        };
        assert!(traversal.check().is_err());
        let dup = PanelDescriptor {
            managed_files: &["a.nix", "a.nix"],
            ..DESC
        };
        assert!(dup.check().is_err());
        let legacy = PanelDescriptor {
            legacy_files: &["/etc/nixos/x.nix"],
            ..DESC
        };
        assert!(legacy.check().is_err());
    }

    #[test]
    fn panel_ids() {
        assert!(is_valid_panel_id("firewall"));
        assert!(is_valid_panel_id("network-shares"));
        assert!(!is_valid_panel_id("network_shares"));
        assert!(!is_valid_panel_id("-x"));
        assert!(!is_valid_panel_id("x-"));
        assert!(!is_valid_panel_id(""));
    }
}
