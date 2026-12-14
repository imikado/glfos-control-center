//! Domaine de la fonctionnalité `accounts` : comptes affichés, création,
//! suppression et leurs garde-fous. **Sans E/S** (§4.1, §4.8).
//!
//! Les noms de comptes finissent dans du Nix et dans des commandes root : la
//! validation est une liste blanche (`^[a-z_][a-z0-9_-]{0,31}$`), elle refuse
//! `root`, les comptes système et `nixbld*`. Le mot de passe est un
//! `SecretString` : il n'est jamais affiché, ni journalisé, ni écrit dans un
//! fichier ; il ne voyage que vers l'entrée standard du helper.

use std::collections::{BTreeMap, BTreeSet};

use glfos_customized::accounts::{
    is_account_name, is_description, is_reserved, Accounts, ManagedAccount,
};
use secrecy::{ExposeSecret, SecretString};

use crate::shared::SystemView;

/// Longueur minimale d'un mot de passe, en caractères.
pub const PASSWORD_MIN: usize = 8;
/// Longueur maximale d'un mot de passe, en octets : yescrypt échoue au-delà.
pub const PASSWORD_MAX: usize = 256;

/// Ce qui ne va pas dans un identifiant de compte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    /// Hors du motif `^[a-z_][a-z0-9_-]{0,31}$`.
    Pattern,
    /// Nom réservé (`root`, comptes système…).
    Reserved,
    /// Déjà pris.
    Taken,
}

impl NameProblem {
    /// Message (msgid) affiché sous la ligne.
    pub fn message(self) -> &'static str {
        match self {
            NameProblem::Pattern => {
                "Use lowercase letters, digits, hyphens and underscores, up to 32 characters, starting with a letter or an underscore"
            }
            NameProblem::Reserved => "This name is reserved for the system",
            NameProblem::Taken => "This account already exists",
        }
    }
}

/// Ce qui ne va pas dans un mot de passe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordProblem {
    /// Moins de [`PASSWORD_MIN`] caractères.
    TooShort,
    /// Plus de [`PASSWORD_MAX`] octets.
    TooLong,
    /// Caractère de contrôle (le hachage coupe au premier `\r`).
    Forbidden,
}

impl PasswordProblem {
    /// Message (msgid).
    pub fn message(self) -> &'static str {
        match self {
            PasswordProblem::TooShort => "The password must have at least 8 characters",
            PasswordProblem::TooLong => "The password is too long",
            PasswordProblem::Forbidden => "The password contains a forbidden character",
        }
    }
}

/// Règles du mot de passe : ni caractère de contrôle, 8 caractères au moins,
/// 256 octets au plus.
pub fn password_problem(password: &str) -> Option<PasswordProblem> {
    if password.chars().any(char::is_control) {
        Some(PasswordProblem::Forbidden)
    } else if password.len() > PASSWORD_MAX {
        Some(PasswordProblem::TooLong)
    } else if password.chars().count() < PASSWORD_MIN {
        Some(PasswordProblem::TooShort)
    } else {
        None
    }
}

/// Refus d'une création.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateError {
    /// Identifiant refusé.
    Name(NameProblem),
    /// Nom complet refusé (trop long, caractère interdit).
    Description,
    /// Mot de passe refusé.
    Password(PasswordProblem),
}

/// Pourquoi un compte ne peut pas être supprimé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undeletable {
    /// Pas créé par le Control Center (ou déjà supprimé).
    NotManaged,
    /// Le compte qui exécute l'interface.
    Caller,
    /// Dernier administrateur.
    LastAdmin,
}

impl Undeletable {
    /// Message (msgid).
    pub fn message(self) -> &'static str {
        match self {
            Undeletable::NotManaged => "Only accounts created here can be deleted",
            Undeletable::Caller => "The account you are using cannot be deleted",
            Undeletable::LastAdmin => "The last administrator cannot be deleted",
        }
    }
}

/// Nature d'une ligne de la liste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountKind {
    /// Créé ici : groupes modifiables, suppression possible.
    Managed,
    /// Défini par `configuration.nix` : groupes modifiables, jamais supprimé.
    Installed,
    /// Hors de la configuration ou recopié tel quel : verrouillé.
    Foreign,
    /// À créer à la prochaine application.
    New,
    /// À supprimer à la prochaine application.
    Deleted,
}

/// Une ligne de la liste des comptes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    /// Identifiant.
    pub name: String,
    /// Nom complet.
    pub description: String,
    /// Administrateur (`wheel`).
    pub admin: bool,
    /// Nature.
    pub kind: AccountKind,
}

/// Compte à créer. `Debug` n'affiche pas le mot de passe.
#[derive(Debug, Clone)]
pub struct NewAccount {
    /// Nom complet.
    pub description: String,
    /// Membre de `wheel`.
    pub admin: bool,
    password: SecretString,
}

impl NewAccount {
    /// Mot de passe, à exposer le plus tard possible (entrée standard du
    /// helper).
    pub fn password(&self) -> SecretString {
        SecretString::from(self.password.expose_secret().to_owned())
    }
}

/// Comptes lus, comptes à créer, comptes à supprimer.
#[derive(Debug, Clone, Default)]
pub struct AccountsModel {
    system: SystemView,
    managed: BTreeMap<String, ManagedAccount>,
    untracked: BTreeSet<String>,
    created: BTreeMap<String, NewAccount>,
    deleted: BTreeSet<String>,
}

impl AccountsModel {
    /// Charge les comptes lus.
    pub fn load(&mut self, system: SystemView, accounts: &Accounts) {
        self.system = system;
        self.managed = accounts.managed.clone();
        self.untracked = accounts.untracked.keys().cloned().collect();
        self.created.clear();
        self.deleted.clear();
    }

    /// Oublie tout.
    pub fn unload(&mut self) {
        *self = Self::default();
    }

    /// Revient à l'état chargé.
    pub fn discard(&mut self) {
        self.created.clear();
        self.deleted.clear();
    }

    /// Comptes à créer.
    pub fn created(&self) -> &BTreeMap<String, NewAccount> {
        &self.created
    }

    /// Comptes à supprimer.
    pub fn deleted(&self) -> &BTreeSet<String> {
        &self.deleted
    }

    /// Comptes créés ici, lus (suivis).
    pub fn managed(&self) -> &BTreeMap<String, ManagedAccount> {
        &self.managed
    }

    /// Des modifications attendent d'être appliquées.
    pub fn changed(&self) -> bool {
        !self.created.is_empty() || !self.deleted.is_empty()
    }

    /// Compte existant dont les groupes peuvent être complétés : déclaré à
    /// NixOS et non recopié tel quel.
    pub fn is_editable_existing(&self, name: &str) -> bool {
        self.system.is_declared(name) && !self.untracked.contains(name)
    }

    /// Les groupes de ce compte peuvent être modifiés.
    pub fn is_editable(&self, name: &str) -> bool {
        self.created.contains_key(name)
            || self.managed.contains_key(name)
            || self.is_editable_existing(name)
    }

    /// Problème d'un identifiant de compte à créer.
    pub fn name_problem(&self, name: &str) -> Option<NameProblem> {
        if !is_account_name(name) {
            Some(NameProblem::Pattern)
        } else if is_reserved(name) {
            Some(NameProblem::Reserved)
        } else if self.system.user(name).is_some()
            || self.managed.contains_key(name)
            || self.untracked.contains(name)
            || self.created.contains_key(name)
        {
            Some(NameProblem::Taken)
        } else {
            None
        }
    }

    /// Problème d'un compte déjà à créer (revérification avant l'application).
    pub fn name_problem_for_created(&self, name: &str) -> Option<NameProblem> {
        if !is_account_name(name) {
            Some(NameProblem::Pattern)
        } else if is_reserved(name) {
            Some(NameProblem::Reserved)
        } else if self.system.user(name).is_some()
            || self.managed.contains_key(name)
            || self.untracked.contains(name)
        {
            Some(NameProblem::Taken)
        } else {
            None
        }
    }

    /// Cas d'usage : crée un compte (effectif à l'application).
    pub fn create(
        &mut self,
        name: &str,
        description: &str,
        admin: bool,
        password: SecretString,
    ) -> Result<(), CreateError> {
        if let Some(problem) = self.name_problem(name) {
            return Err(CreateError::Name(problem));
        }
        if !is_description(description) {
            return Err(CreateError::Description);
        }
        if let Some(problem) = password_problem(password.expose_secret()) {
            return Err(CreateError::Password(problem));
        }
        self.created.insert(
            name.to_owned(),
            NewAccount {
                description: description.to_owned(),
                admin,
                password,
            },
        );
        Ok(())
    }

    /// Cas d'usage : annule la création d'un compte.
    pub fn cancel_creation(&mut self, name: &str) -> bool {
        self.created.remove(name).is_some()
    }

    /// Un compte créé ici peut-il être supprimé ? Ni le compte courant, ni
    /// le dernier administrateur (le helper refuse de même).
    pub fn deletable(&self, name: &str) -> Result<(), Undeletable> {
        if !self.managed.contains_key(name) {
            return Err(Undeletable::NotManaged);
        }
        if self.system.current_name() == Some(name) {
            return Err(Undeletable::Caller);
        }
        let admins = self.system.admins();
        let remaining = admins
            .iter()
            .filter(|a| a.as_str() != name && !self.deleted.contains(*a))
            .count();
        if admins.contains(name) && remaining == 0 {
            return Err(Undeletable::LastAdmin);
        }
        Ok(())
    }

    /// Cas d'usage : marque un compte pour suppression.
    pub fn delete(&mut self, name: &str) -> Result<(), Undeletable> {
        self.deletable(name)?;
        self.deleted.insert(name.to_owned());
        Ok(())
    }

    /// Cas d'usage : retire la marque de suppression.
    pub fn keep(&mut self, name: &str) -> bool {
        self.deleted.remove(name)
    }

    /// Lignes affichées : comptes humains du système, comptes gérés absents de
    /// `/etc/passwd`, puis comptes à créer.
    pub fn rows(&self) -> Vec<AccountRow> {
        let admins = self.system.admins();
        let kind = |name: &str| {
            if self.deleted.contains(name) {
                AccountKind::Deleted
            } else if self.managed.contains_key(name) {
                AccountKind::Managed
            } else if self.is_editable_existing(name) {
                AccountKind::Installed
            } else {
                AccountKind::Foreign
            }
        };
        let mut rows: Vec<AccountRow> = self
            .system
            .humans()
            .map(|user| {
                let managed = self.managed.get(&user.name);
                AccountRow {
                    name: user.name.clone(),
                    description: managed.map_or(&user.gecos, |m| &m.description).clone(),
                    admin: admins.contains(&user.name) || managed.is_some_and(|m| m.admin),
                    kind: kind(&user.name),
                }
            })
            .collect();
        for (name, account) in &self.managed {
            if !rows.iter().any(|r| &r.name == name) {
                rows.push(AccountRow {
                    name: name.clone(),
                    description: account.description.clone(),
                    admin: account.admin,
                    kind: kind(name),
                });
            }
        }
        for (name, account) in &self.created {
            rows.push(AccountRow {
                name: name.clone(),
                description: account.description.clone(),
                admin: account.admin,
                kind: AccountKind::New,
            });
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::system;

    fn model() -> AccountsModel {
        let mut accounts = Accounts::default();
        for name in ["alice", "bob"] {
            accounts.managed.insert(
                name.into(),
                ManagedAccount {
                    description: format!("{name} account"),
                    admin: name == "alice",
                    groups: BTreeSet::new(),
                },
            );
        }
        let mut model = AccountsModel::default();
        model.load(system(), &accounts);
        model
    }

    fn secret(s: &str) -> SecretString {
        SecretString::from(s.to_owned())
    }

    #[test]
    fn names_are_checked_against_a_whitelist() {
        let model = model();
        assert_eq!(model.name_problem("dave"), None);
        for bad in [
            "",
            "Dave",
            "da ve",
            "d;ve",
            "../x",
            "$(id)",
            "a\nb",
            "é",
            &"a".repeat(33),
            "1abc",
            "-a",
        ] {
            assert_eq!(
                model.name_problem(bad),
                Some(NameProblem::Pattern),
                "{bad:?}"
            );
        }
        for reserved in [
            "root",
            "nobody",
            "nixbld1",
            "systemd-resolve",
            "wheel",
            "sshd",
        ] {
            assert_eq!(
                model.name_problem(reserved),
                Some(NameProblem::Reserved),
                "{reserved}"
            );
        }
        assert_eq!(model.name_problem("alice"), Some(NameProblem::Taken));
        assert_eq!(model.name_problem("glfuser"), Some(NameProblem::Taken));
    }

    #[test]
    fn password_rules() {
        assert_eq!(password_problem("correct horse"), None);
        assert_eq!(password_problem("éééééééé"), None);
        assert_eq!(password_problem("1234567"), Some(PasswordProblem::TooShort));
        assert_eq!(password_problem(""), Some(PasswordProblem::TooShort));
        for forbidden in [
            "12345678\n",
            "1234\u{0}5678",
            "\rabcdefgh",
            "abc\tdefghijk",
            "abcdefgh\u{7f}",
        ] {
            assert_eq!(
                password_problem(forbidden),
                Some(PasswordProblem::Forbidden)
            );
        }
        assert_eq!(password_problem(&"a".repeat(PASSWORD_MAX)), None);
        assert_eq!(
            password_problem(&"a".repeat(PASSWORD_MAX + 1)),
            Some(PasswordProblem::TooLong)
        );
    }

    #[test]
    fn creation_is_validated_and_can_be_cancelled() {
        let mut model = model();
        assert_eq!(
            model.create("root", "", false, secret("longenough")),
            Err(CreateError::Name(NameProblem::Reserved))
        );
        assert_eq!(
            model.create("dave", "a:b", false, secret("longenough")),
            Err(CreateError::Description)
        );
        assert_eq!(
            model.create("dave", "Dave", false, secret("short")),
            Err(CreateError::Password(PasswordProblem::TooShort))
        );
        assert!(!model.changed());
        model
            .create("dave", "Dave", true, secret("longenough"))
            .unwrap();
        assert!(model.changed());
        assert_eq!(
            model.create("dave", "", false, secret("longenough")),
            Err(CreateError::Name(NameProblem::Taken))
        );
        assert!(!format!("{model:?}").contains("longenough"));
        assert!(model.cancel_creation("dave"));
        assert!(!model.changed());
    }

    #[test]
    fn deletion_guards() {
        let mut model = model();
        // Compte courant : jamais.
        assert_eq!(model.deletable("glfuser"), Err(Undeletable::NotManaged));
        // Géré, administrateur, mais pas le dernier (glfuser reste).
        assert_eq!(model.deletable("alice"), Ok(()));
        assert_eq!(model.deletable("bob"), Ok(()));
        assert_eq!(model.deletable("nobody"), Err(Undeletable::NotManaged));
        model.delete("alice").unwrap();
        assert_eq!(
            model
                .rows()
                .iter()
                .find(|r| r.name == "alice")
                .map(|r| r.kind),
            Some(AccountKind::Deleted)
        );
        assert!(model.keep("alice"));
        // Le compte courant géré n'est pas supprimable.
        let mut sys = system();
        sys.current_uid = 1001;
        let mut accounts = Accounts::default();
        accounts
            .managed
            .insert("alice".into(), ManagedAccount::default());
        model.load(sys, &accounts);
        assert_eq!(model.deletable("alice"), Err(Undeletable::Caller));
    }

    #[test]
    fn the_last_administrator_cannot_be_deleted() {
        let mut sys = system();
        sys.groups[0].members = vec!["alice".into()];
        let mut accounts = Accounts::default();
        accounts
            .managed
            .insert("alice".into(), ManagedAccount::default());
        let mut model = AccountsModel::default();
        model.load(sys, &accounts);
        assert_eq!(model.delete("alice"), Err(Undeletable::LastAdmin));
    }

    #[test]
    fn rows_distinguish_managed_installed_and_foreign() {
        let mut sys = system();
        sys.declared = Some(["glfuser", "alice"].iter().map(|s| s.to_string()).collect());
        let mut accounts = Accounts::default();
        accounts.managed.insert(
            "alice".into(),
            ManagedAccount {
                description: "Alice".into(),
                admin: true,
                groups: BTreeSet::new(),
            },
        );
        accounts
            .managed
            .insert("ghost".into(), ManagedAccount::default());
        let mut model = AccountsModel::default();
        model.load(sys, &accounts);
        let kinds: BTreeMap<String, AccountKind> =
            model.rows().into_iter().map(|r| (r.name, r.kind)).collect();
        assert_eq!(kinds["glfuser"], AccountKind::Installed);
        assert_eq!(kinds["alice"], AccountKind::Managed);
        assert_eq!(kinds["bob"], AccountKind::Foreign);
        assert_eq!(kinds["ghost"], AccountKind::Managed);
        assert!(!kinds.contains_key("root"));
        assert!(model.is_editable("glfuser") && !model.is_editable("bob"));
    }
}
