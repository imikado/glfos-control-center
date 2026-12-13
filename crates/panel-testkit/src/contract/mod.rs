//! Suite de contrat des panneaux (spec §8.2, ligne « Contrat des panneaux »).
//!
//! Une même suite vérifie, sur n'importe quel panneau :
//!
//! | [`Check`] | Ce qui est vérifié | Spec |
//! |---|---|---|
//! | `Descriptor` | descripteur valide, cohérent avec le backend et le handler | §4.3, §4.7 |
//! | `RoundTrip` | génération → lecture → mêmes données ; point fixe après application | §4.5, §8.2 |
//! | `FingerprintIdentical` | empreinte identique : JSON seul, rien à réécrire | §4.5 |
//! | `FingerprintModifiedRecognized` | `.nix` modifié et repris, puis régénéré à l'identique | §4.5 |
//! | `FingerprintModifiedUnrecognized` | `.nix` non reconnu : `Degraded`, rien n'est écrasé | §4.5 |
//! | `FingerprintJsonMissing` | `.nix` présent, JSON absent : relecture du `.nix` | §4.5 |
//! | `FingerprintNixMissing` | JSON présent, `.nix` absent : régénéré | §4.5 |
//! | `FingerprintFutureVersion` | JSON illisible ou d'une version future : `Degraded` | §4.5 |
//! | `ManagedFiles` | fichiers produits = `managed_files` | §4.3, §4.6 |
//! | `ExpectedState` | chaque opération porte l'état du fichier tel qu'il a été lu | §5.8 |
//! | `Discard` | `discard` revient exactement à l'état chargé | §4.3 |
//! | `ReadErrorDegraded` | toute erreur de lecture → `Degraded`, jamais un état vide | §4.3 |
//! | `MigrationsIdempotent` | migration relancée sur un système migré : aucune opération | §4.6 |
//! | `LegacyFiles` | les migrations ne touchent que `legacy_files` (et leurs imports) | §4.6, §5.2 |
//! | `Deterministic` | même entrée, même sortie, octet pour octet | §4.5 |
//! | `NoSecretLeak` | aucun secret dans `Debug`, le plan sérialisé ou les fichiers | §5.2, §8.1 |
//! | `Actions` | chaque action est acceptée par le `PrivilegedHandler` du panneau | §4.4, §5.2 |
//!
//! Sans fixture, la suite fait tout ce qui ne demande pas de connaître le
//! panneau ; les vérifications qui ont besoin de données (un état à écrire,
//! un ancien fichier, un secret) sont alors **sautées** et signalées. Les
//! fixtures se donnent au constructeur ([`ContractSuite::edit`],
//! [`ContractSuite::secret`], [`ContractSuite::legacy`]) ou à la macro
//! [`contract_suite!`](crate::contract_suite).

mod checks;
mod macros;
pub mod probe;
pub mod session;

use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};

use glfos_core::contract::Ports;
use glfos_panel_api::secrecy::SecretString;
use glfos_panel_api::{
    Availability, ChangeDescription, Contribution, Issue, LoadJob, Loaded, Migration, PanelBackend,
    PanelDescriptor, PanelError, PrivilegedHandler, ValidationError,
};

use crate::tree::NixosTree;

pub use session::{load, Observation, Session};

/// Une vérification de la suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Check {
    /// Descripteur valide.
    Descriptor,
    /// Génération → lecture → mêmes données.
    RoundTrip,
    /// Empreinte identique.
    FingerprintIdentical,
    /// `.nix` modifié et repris.
    FingerprintModifiedRecognized,
    /// `.nix` modifié non reconnu.
    FingerprintModifiedUnrecognized,
    /// JSON absent.
    FingerprintJsonMissing,
    /// `.nix` absent.
    FingerprintNixMissing,
    /// JSON illisible ou d'une version future.
    FingerprintFutureVersion,
    /// Fichiers produits = `managed_files`.
    ManagedFiles,
    /// État attendu des fichiers dans les opérations.
    ExpectedState,
    /// `discard`.
    Discard,
    /// Erreur de lecture → `Degraded`.
    ReadErrorDegraded,
    /// Migrations idempotentes.
    MigrationsIdempotent,
    /// Migrations limitées à `legacy_files`.
    LegacyFiles,
    /// Sortie déterministe.
    Deterministic,
    /// Aucun secret dans `Debug` ni dans la contribution sérialisée.
    NoSecretLeak,
    /// Actions acceptées par le handler du panneau.
    Actions,
}

impl Check {
    /// Toutes les vérifications, dans l'ordre du tableau du module.
    pub const ALL: [Check; 17] = [
        Check::Descriptor,
        Check::RoundTrip,
        Check::FingerprintIdentical,
        Check::FingerprintModifiedRecognized,
        Check::FingerprintModifiedUnrecognized,
        Check::FingerprintJsonMissing,
        Check::FingerprintNixMissing,
        Check::FingerprintFutureVersion,
        Check::ManagedFiles,
        Check::ExpectedState,
        Check::Discard,
        Check::ReadErrorDegraded,
        Check::MigrationsIdempotent,
        Check::LegacyFiles,
        Check::Deterministic,
        Check::NoSecretLeak,
        Check::Actions,
    ];
}

/// Résultat d'une vérification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Vérification réussie.
    Passed,
    /// Vérification impossible sans fixture (raison).
    Skipped(String),
    /// Vérification échouée (explication).
    Failed(String),
}

impl Outcome {
    /// Vrai si la vérification a échoué.
    pub fn is_failed(&self) -> bool {
        matches!(self, Outcome::Failed(_))
    }
}

/// Rapport de [`ContractSuite::run_all`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Panneau vérifié.
    pub panel: String,
    /// Résultat de chaque vérification.
    pub outcomes: Vec<(Check, Outcome)>,
}

impl Report {
    /// Vérifications échouées.
    pub fn failures(&self) -> Vec<(Check, &str)> {
        self.outcomes
            .iter()
            .filter_map(|(c, o)| match o {
                Outcome::Failed(m) => Some((*c, m.as_str())),
                _ => None,
            })
            .collect()
    }

    /// Vérifications sautées.
    pub fn skipped(&self) -> Vec<Check> {
        self.outcomes
            .iter()
            .filter(|(_, o)| matches!(o, Outcome::Skipped(_)))
            .map(|(c, _)| *c)
            .collect()
    }

    /// Panique avec le détail si une vérification a échoué.
    pub fn assert_passed(&self) {
        let failures = self.failures();
        if !failures.is_empty() {
            panic!("{self}");
        }
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "panel contract suite for {:?}:", self.panel)?;
        for (check, outcome) in &self.outcomes {
            match outcome {
                Outcome::Passed => writeln!(f, "  ok      {check:?}")?,
                Outcome::Skipped(why) => writeln!(f, "  skipped {check:?}: {why}")?,
                Outcome::Failed(why) => writeln!(f, "  FAILED  {check:?}: {why}")?,
            }
        }
        Ok(())
    }
}

type Factory<B> = Box<dyn Fn(&Ports) -> B>;
type Edit<B> = Box<dyn Fn(&mut B)>;
type SetSecret<B> = Box<dyn Fn(&mut B, SecretString)>;
type DebugFn<B> = Box<dyn Fn(&B) -> Option<String>>;

/// Valeur de secret injectée par [`ContractSuite::secret`], recherchée dans
/// toutes les sorties du panneau.
pub const CANARY_SECRET: &str = "glfos-contract-canary-7f3a9c1e";

/// La suite de contrat, configurée pour un panneau.
///
/// ```
/// use glfos_panel_testkit::contract::{Check, ContractSuite, Outcome};
///
/// let suite = ContractSuite::new(glfos_panel_demo::descriptor(), glfos_panel_demo::backend)
///     .handler(glfos_panel_demo::privileged_handler())
///     .edit(|b| {
///         b.set_enabled(true);
///         b.set_message("Hello");
///     });
/// assert_eq!(suite.check(Check::RoundTrip), Outcome::Passed);
/// ```
pub struct ContractSuite<B> {
    descriptor: &'static PanelDescriptor,
    factory: Factory<B>,
    handler: Option<Box<dyn PrivilegedHandler>>,
    edit: Option<Edit<B>>,
    secret: Option<SetSecret<B>>,
    legacy: Vec<(String, NixosTree)>,
    debug: Option<DebugFn<B>>,
    base: NixosTree,
}

impl<B: PanelBackend> ContractSuite<B> {
    /// Suite pour le panneau `descriptor`, dont les backends sont construits
    /// par `factory` (en pratique la fonction `backend` de la crate `core`).
    pub fn new(
        descriptor: &'static PanelDescriptor,
        factory: impl Fn(&Ports) -> B + 'static,
    ) -> Self {
        ContractSuite {
            descriptor,
            factory: Box::new(factory),
            handler: None,
            edit: None,
            secret: None,
            legacy: Vec::new(),
            debug: None,
            base: NixosTree::fresh_install(),
        }
    }

    /// Handler des actions root du panneau (`privileged_handler()`).
    pub fn handler(mut self, handler: Option<Box<dyn PrivilegedHandler>>) -> Self {
        self.handler = handler;
        self
    }

    /// Fixture : cas d'usage qui modifie un panneau chargé sur une
    /// installation fraîche, de sorte qu'il ait des fichiers à écrire. Il doit
    /// **fixer** des valeurs (pas les basculer) : appliqué deux fois, il donne
    /// le même état. Il peut aussi demander des actions root.
    pub fn edit(mut self, edit: impl Fn(&mut B) + 'static) -> Self {
        self.edit = Some(Box::new(edit));
        self
    }

    /// Fixture : saisit un secret dans le panneau (mot de passe…), que la
    /// suite recherche ensuite dans toutes les sorties ([`CANARY_SECRET`]).
    pub fn secret(mut self, set: impl Fn(&mut B, SecretString) + 'static) -> Self {
        self.secret = Some(Box::new(set));
        self
    }

    /// Fixture : arborescence où une ancienne application a écrit ses
    /// fichiers ; le panneau doit y détecter une migration.
    pub fn legacy(mut self, name: &str, tree: NixosTree) -> Self {
        self.legacy.push((name.to_owned(), tree));
        self
    }

    /// `Debug` du backend, s'il existe (posé par la macro).
    pub fn debug_with(mut self, debug: impl Fn(&B) -> Option<String> + 'static) -> Self {
        self.debug = Some(Box::new(debug));
        self
    }

    /// Remplace l'installation fraîche de départ.
    pub fn base(mut self, tree: NixosTree) -> Self {
        self.base = tree;
        self
    }

    /// Descripteur vérifié.
    pub fn descriptor(&self) -> &'static PanelDescriptor {
        self.descriptor
    }

    /// Exécute une vérification. Un panic du panneau est un échec.
    pub fn check(&self, check: Check) -> Outcome {
        match catch_unwind(AssertUnwindSafe(|| checks::run(self, check))) {
            Ok(Ok(())) => Outcome::Passed,
            Ok(Err(checks::Stop::Skip(why))) => Outcome::Skipped(why),
            Ok(Err(checks::Stop::Fail(why))) => Outcome::Failed(why),
            Err(payload) => {
                Outcome::Failed(format!("panicked: {}", session::panic_message(&*payload)))
            }
        }
    }

    /// Exécute une vérification et panique si elle échoue (une vérification
    /// sautée est signalée sur la sortie d'erreur).
    pub fn run(&self, check: Check) {
        match self.check(check) {
            Outcome::Passed => {}
            Outcome::Skipped(why) => {
                eprintln!("{} {check:?}: skipped, {why}", self.descriptor.id)
            }
            Outcome::Failed(why) => panic!("{} {check:?} failed: {why}", self.descriptor.id),
        }
    }

    /// Exécute toutes les vérifications.
    pub fn run_all(&self) -> Report {
        Report {
            panel: self.descriptor.id.to_owned(),
            outcomes: Check::ALL.iter().map(|c| (*c, self.check(*c))).collect(),
        }
    }
}

/// Applique `configure` à une suite (utilisé par la macro, pour que le type
/// du paramètre de la fermeture soit déduit).
pub fn configure<B: PanelBackend>(
    suite: ContractSuite<B>,
    configure: impl FnOnce(ContractSuite<B>) -> ContractSuite<B>,
) -> ContractSuite<B> {
    configure(suite)
}

/// Backend d'un registre (`Box<dyn PanelBackend>`), pour lancer la suite sur
/// chaque panneau de `glfos_registry::backends()`.
pub struct BoxedBackend(pub Box<dyn PanelBackend>);

impl PanelBackend for BoxedBackend {
    fn descriptor(&self) -> &'static PanelDescriptor {
        self.0.descriptor()
    }
    fn load_job(&self) -> LoadJob {
        self.0.load_job()
    }
    fn on_loaded(&mut self, loaded: Loaded) -> Result<(), PanelError> {
        self.0.on_loaded(loaded)
    }
    fn on_load_failed(&mut self, error: PanelError) {
        self.0.on_load_failed(error)
    }
    fn availability(&self) -> Availability {
        self.0.availability()
    }
    fn health(&self) -> Vec<Issue> {
        self.0.health()
    }
    fn has_pending_changes(&self) -> bool {
        self.0.has_pending_changes()
    }
    fn pending_summary(&self) -> Vec<ChangeDescription> {
        self.0.pending_summary()
    }
    fn validate(&self) -> Result<(), Vec<ValidationError>> {
        self.0.validate()
    }
    fn contribution(&self) -> Result<Contribution, PanelError> {
        self.0.contribution()
    }
    fn discard(&mut self) {
        self.0.discard()
    }
    fn rebase(&mut self, loaded: Loaded) -> Result<bool, PanelError> {
        self.0.rebase(loaded)
    }
    fn migrations(&self) -> Vec<Box<dyn Migration>> {
        self.0.migrations()
    }
}
