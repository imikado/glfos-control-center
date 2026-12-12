//! Édition du texte Nix dont le pipeline a besoin (spec §4.5, §4.6).
//!
//! `glfos-core` ne peut pas dépendre de `glfos-nix` (qui dépend de lui) :
//! le pipeline décrit donc ce qu'il attend par un trait, implémenté au-dessus
//! de `glfos-nix` (arbre syntaxique `rnix`, jamais d'expression régulière).
//! L'interface et le helper utilisent la même implémentation : le contenu de
//! `GLF-Apps/default.nix` calculé par l'interface est recalculé à l'identique
//! par le helper, qui refuse le plan s'il diffère.

/// Opérations sur le texte des fichiers Nix utilisées par le pipeline.
///
/// Toutes les fonctions sont **pures** (texte → texte) : aucune E/S. Une
/// erreur est un message en anglais, sans secret (les fichiers concernés
/// n'en contiennent pas).
pub trait NixEditor: Send + Sync {
    /// Contenu de `customConfig/GLF-Apps/default.nix` important `modules`
    /// (chemins relatifs à `GLF-Apps/`, ex. `./firewall/firewall.nix`), dans
    /// l'ordre donné (§4.6 « Chaîne des imports »).
    fn render_index(&self, modules: &[String]) -> Result<String, String>;

    /// Vrai si le module `source` importe `import` (ex. `./GLF-Apps` dans
    /// `customConfig/default.nix`, `./customConfig` dans `configuration.nix`).
    /// Erreur si la structure n'est pas reconnue (`imports` calculé…).
    fn has_import(&self, source: &str, import: &str) -> Result<bool, String>;

    /// Ajoute `import` de façon idempotente (§4.6, tableau « Insertion »).
    /// Erreur si l'ajout automatique est impossible (`imports` calculé, corps
    /// en `lib.mkMerge`…) : l'utilisateur doit ajouter la ligne à la main.
    fn add_import(&self, source: &str, import: &str) -> Result<String, String>;

    /// Retire `import` s'il est présent (migration, §4.6) ; texte inchangé sinon.
    fn remove_import(&self, source: &str, import: &str) -> Result<String, String>;

    /// Remplace le corps de la région balisée `region` (ex. `glf-customizer
    /// managed`) par `body`, le reste du fichier étant conservé à l'octet près.
    /// Erreur si la région n'existe pas.
    fn replace_region(&self, source: &str, region: &str, body: &str) -> Result<String, String>;

    /// Retire le bloc `block` (ex. `fileSystems."/data"`) d'un fichier
    /// (migration des disques, §4.6). Erreur si le bloc n'est pas reconnu.
    fn remove_block(&self, source: &str, block: &str) -> Result<String, String>;

    /// Nom de la configuration de `flake.nix` (`nixosConfigurations.<nom>`,
    /// `GLF-OS` par défaut), aligné sur glf-update (§4.5).
    fn flake_configuration(&self, flake: &str) -> String;

    /// Vrai si le schéma du flake (`# GLF-FLAKE-SCHEMA: <n>`) est connu (§4.5,
    /// §5.8) : sinon, le Control Center n'écrit pas dans `flake.nix`.
    fn flake_schema_supported(&self, flake: &str) -> bool;
}
