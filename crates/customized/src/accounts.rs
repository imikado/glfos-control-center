//! Nom de la machine et comptes du mode avancé : validations et modèle des
//! comptes, repris de `domain/accounts.rs` de glf-customizer.
//!
//! Les mots de passe ne sont **pas** ici : ils passent par `Secret` de
//! `glfos-panel-api` (panneau Utilisateurs). Ne sont portés que les types qui
//! s'écrivent dans `customized.nix` et dans l'état durable.

use std::collections::{BTreeMap, BTreeSet};

/// Dossier des empreintes de mots de passe, lues par root à l'activation
/// (chemin **écrit dans `customized.nix`** : il ne suit pas `GLFOS_CC_ROOT`).
pub const HASH_DIR: &str = "/var/lib/glf-customizer/accounts";
/// Groupe des administrateurs.
pub const ADMIN_GROUP: &str = "wheel";
/// Longueur maximale du nom complet, en caractères.
pub const DESCRIPTION_MAX: usize = 64;
/// Clé du bloc `advanced` de l'état durable : liste des comptes gérés.
pub const ACCOUNTS_KEY: &str = "accounts";
/// Préfixe des clés `groups.<compte>` du bloc `advanced`.
pub const GROUPS_PREFIX: &str = "groups.";

/// Noms de comptes système, existants ou à venir.
const RESERVED: &[&str] = &[
    "adm",
    "admin",
    "avahi",
    "bin",
    "colord",
    "daemon",
    "dhcpcd",
    "flatpak",
    "ftp",
    "games",
    "gdm",
    "geoclue",
    "halt",
    "mail",
    "messagebus",
    "news",
    "nobody",
    "nogroup",
    "nscd",
    "operator",
    "pipewire",
    "polkituser",
    "pulse",
    "root",
    "rtkit",
    "sddm",
    "shutdown",
    "sshd",
    "sync",
    "sys",
    "systemd",
    "users",
    "uucp",
    "wheel",
];

/// Identifiant de compte ou de groupe : `^[a-z_][a-z0-9_-]{0,31}$`.
///
/// ```
/// use glfos_customized::accounts::is_account_name;
/// assert!(is_account_name("alice_2"));
/// assert!(!is_account_name("Alice"));
/// assert!(!is_account_name(""));
/// ```
pub fn is_account_name(s: &str) -> bool {
    let mut chars = s.chars();
    s.len() <= 32
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Noms de comptes système, existants ou à venir.
pub fn is_reserved(name: &str) -> bool {
    RESERVED.contains(&name) || name.starts_with("nixbld") || name.starts_with("systemd-")
}

/// Nom de machine : `^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$`.
///
/// ```
/// use glfos_customized::accounts::is_hostname;
/// assert!(is_hostname("glf-laptop"));
/// assert!(!is_hostname("-bad"));
/// assert!(!is_hostname("Glf"));
/// ```
pub fn is_hostname(s: &str) -> bool {
    let bytes = s.as_bytes();
    let alnum = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    (1..=63).contains(&bytes.len())
        && bytes.first().is_some_and(alnum)
        && bytes.last().is_some_and(alnum)
        && bytes.iter().all(|c| alnum(c) || *c == b'-')
}

/// Nom complet : 64 caractères au plus, ni caractère de contrôle ni `:`
/// (champ de `/etc/passwd`), ni `<<<` ou `>>>` qui imiteraient un marqueur de
/// région de `customized.nix`.
pub fn is_description(s: &str) -> bool {
    s.chars().count() <= DESCRIPTION_MAX
        && !s.chars().any(|c| c.is_control() || c == ':')
        && !s.contains("<<<")
        && !s.contains(">>>")
}

/// Chemin du fichier d'empreinte d'un compte (écrit dans `customized.nix`).
pub fn hash_path(name: &str) -> String {
    format!("{HASH_DIR}/{name}.hash")
}

/// Compte créé par le Customizer : déclaration complète dans la région.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManagedAccount {
    /// Nom complet.
    pub description: String,
    /// Membre de `wheel`.
    pub admin: bool,
    /// Groupes de la liste publiée, sans `wheel`.
    pub groups: BTreeSet<String>,
}

impl ManagedAccount {
    /// `extraGroups` écrit : `wheel` d'abord pour un administrateur.
    pub fn extra_groups(&self) -> Vec<String> {
        let admin = self.admin.then(|| ADMIN_GROUP.to_string());
        admin
            .into_iter()
            .chain(self.groups.iter().filter(|g| *g != ADMIN_GROUP).cloned())
            .collect()
    }
}

/// Comptes gérés et groupes ajoutés aux comptes existants.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Accounts {
    /// Comptes créés par le Customizer et suivis dans l'état durable.
    pub managed: BTreeMap<String, ManagedAccount>,
    /// Déclarés dans la région sans être suivis par l'état durable : recopiés
    /// tels quels, ni modifiables ni supprimables.
    pub untracked: BTreeMap<String, ManagedAccount>,
    /// Groupes ajoutés à un compte existant (`users.users."x".extraGroups`).
    pub extra_groups: BTreeMap<String, BTreeSet<String>>,
}

/// Liste `a,b,c` : seuls les identifiants valides sont gardés.
pub fn split_list(value: &str) -> BTreeSet<String> {
    value
        .split(',')
        .filter(|item| is_account_name(item))
        .map(str::to_string)
        .collect()
}

/// Liste `a,b,c` d'un ensemble ordonné.
pub fn join_list<'a>(items: impl IntoIterator<Item = &'a String>) -> String {
    items
        .into_iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(",")
}

impl Accounts {
    /// Aucun compte ni groupe ajouté.
    pub fn is_empty(&self) -> bool {
        self.managed.is_empty()
            && self.untracked.is_empty()
            && self.extra_groups.values().all(BTreeSet::is_empty)
    }

    /// Compte déclaré en entier dans la région, suivi ou non.
    pub fn declares(&self, name: &str) -> bool {
        self.managed.contains_key(name) || self.untracked.contains_key(name)
    }

    /// Groupes ajoutés par le Customizer à un compte, géré ou existant.
    pub fn groups_of(&self, name: &str) -> BTreeSet<String> {
        match self.managed.get(name).or_else(|| self.untracked.get(name)) {
            Some(account) => account.groups.clone(),
            None => self.extra_groups.get(name).cloned().unwrap_or_default(),
        }
    }

    /// Valeurs du bloc `advanced` de l'état durable.
    pub fn durable_values(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        if !self.managed.is_empty() {
            out.insert(ACCOUNTS_KEY.to_string(), join_list(self.managed.keys()));
        }
        let groups = self
            .managed
            .iter()
            .map(|(name, account)| (name, &account.groups))
            .chain(self.extra_groups.iter());
        for (name, groups) in groups.filter(|(_, groups)| !groups.is_empty()) {
            out.insert(format!("{GROUPS_PREFIX}{name}"), join_list(groups));
        }
        out
    }

    /// Reprise : un compte n'est géré que s'il est suivi dans l'état durable
    /// ET déclaré dans la région ; déclaré sans être suivi, il est gardé tel
    /// quel. Les groupes ajoutés de la région gagnent ; ceux de l'état
    /// durable reviennent si la région les a perdus.
    pub fn merge(durable: &BTreeMap<String, String>, region: &Accounts) -> Accounts {
        let listed = durable
            .get(ACCOUNTS_KEY)
            .map(|value| split_list(value))
            .unwrap_or_default();
        let (managed, untracked): (BTreeMap<_, _>, BTreeMap<_, _>) = region
            .managed
            .iter()
            .chain(region.untracked.iter())
            .map(|(name, account)| (name.clone(), account.clone()))
            .partition(|(name, _)| listed.contains(name));
        let mut extra_groups: BTreeMap<String, BTreeSet<String>> = durable
            .iter()
            .filter_map(|(key, value)| {
                let name = key.strip_prefix(GROUPS_PREFIX)?;
                (is_account_name(name) && !listed.contains(name))
                    .then(|| (name.to_string(), split_list(value)))
            })
            .collect();
        for (name, groups) in &region.extra_groups {
            extra_groups.insert(name.clone(), groups.clone());
        }
        extra_groups.retain(|name, groups| {
            groups.remove(ADMIN_GROUP);
            !groups.is_empty() && !managed.contains_key(name) && !untracked.contains_key(name)
        });
        Accounts {
            managed,
            untracked,
            extra_groups,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_published_patterns() {
        assert!(is_account_name("_svc"));
        assert!(!is_account_name("a".repeat(33).as_str()));
        assert!(is_reserved("root") && is_reserved("nixbld3") && is_reserved("systemd-x"));
        assert!(!is_reserved("alice"));
        assert!(is_hostname(&"a".repeat(63)) && !is_hostname(&"a".repeat(64)));
        assert!(!is_hostname("a-") && !is_hostname(""));
        assert!(is_description("Alice Example") && is_description("Zoé \"Z\""));
        assert!(!is_description("a:b") && !is_description("x >>> y") && !is_description("a\nb"));
    }

    #[test]
    fn merge_keeps_untracked_and_restores_durable_groups() {
        let mut region = Accounts::default();
        region
            .managed
            .insert("alice".into(), ManagedAccount::default());
        region
            .managed
            .insert("ghost".into(), ManagedAccount::default());
        let durable: BTreeMap<String, String> = [
            ("accounts".to_string(), "alice".to_string()),
            ("groups.glfuser".to_string(), "docker,wheel".to_string()),
        ]
        .into();
        let merged = Accounts::merge(&durable, &region);
        assert!(merged.managed.contains_key("alice"));
        assert!(merged.untracked.contains_key("ghost"));
        assert_eq!(
            merged.groups_of("glfuser"),
            BTreeSet::from(["docker".to_string()])
        );
        assert_eq!(
            merged.durable_values().get("accounts").map(String::as_str),
            Some("alice")
        );
    }
}
