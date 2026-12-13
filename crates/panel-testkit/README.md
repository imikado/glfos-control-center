# Utiliser panel-testkit

`glfos-panel-testkit` regroupe les outils de test communs à tous les panneaux
(spec §8.2). Propriétaire : TEST-01. On l'ajoute en `[dev-dependencies]` de la
crate `core` d'un panneau :

```toml
[dev-dependencies]
glfos-panel-testkit.workspace = true
```

## 1. La suite de contrat

### Ce qui est déjà fait sans rien écrire

`crates/panel-testkit/tests/registry_contract.rs` lance la suite sur **chaque
panneau du registre** (`glfos_registry::backends()`). Un panneau inscrit par
`cargo xtask new-panel` est donc vérifié dès sa première compilation.

Sans fixture, la suite fait tout ce qui ne demande pas de connaître le
panneau. Elle vérifie notamment :
- le descripteur ;
- une erreur de lecture sur **chaque** fichier lu, qui doit donner `Degraded` ;
- `on_load_failed` ;
- un `.nix` non reconnu ;
- un `settings.json` illisible ou d'une version future ;
- le déterminisme ;
- l'absence de migration sur une installation fraîche.

Les autres vérifications sont **sautées** et listées sur la sortie d'erreur.

### Avec fixtures : `panels/<id>/core/tests/contract.rs`

```rust
use glfos_panel_testkit::NixosTree;

glfos_panel_testkit::contract_suite!(glfos_panel_firewall, |suite| suite
    // Cas d'usage qui donne des fichiers à écrire. Il FIXE des valeurs
    // (appliqué deux fois, il donne le même état).
    .edit(|b| {
        b.add_rule(rule("SSH", 22));
    })
    // Si le panneau saisit un secret (mot de passe…).
    .secret(|b, password| b.set_samba_password("glfuser", password))
    // Arborescence d'une ancienne application : une migration doit y être détectée.
    .legacy("nix-firewall-mngt", NixosTree::fresh_install()
        .with_corpus_file("customConfig/firewall.nix", "firewall/nfm-generated-custom-mixed.nix")
        .unwrap()));
```

La macro génère un test par vérification, dans le module `panel_contract` :
`panel_contract::round_trip`, `panel_contract::discard`, etc. Si
`Backend: Debug`, elle vérifie aussi que le `Debug` du backend ne contient
aucun secret. Un exemple complet est `tests/demo_contract.rs`, sur le panneau
`demo`.

| Vérification | Ce qu'elle exige |
|---|---|
| `Descriptor` | `check()` du descripteur ; `settings.json` présent dans `managed_files` ; `legacy_files` hors de `GLF-Apps/` ; même descripteur que le backend ; `panel_id` du handler |
| `RoundTrip` | après application, un rechargement ne propose plus rien ; refaire l'édition ne réécrit aucun fichier |
| `FingerprintIdentical` | format commun de `settings.json` (`panel`, `data_version`, `generated.<f>.sha256`, `settings`) ; rien à réécrire |
| `FingerprintModifiedRecognized` | un commentaire ajouté au `.nix` est repris ; le `.nix` est régénéré **à l'octet près** |
| `FingerprintModifiedUnrecognized` | `.nix` hors modèle → `Degraded` ; une édition ne produit aucune contribution |
| `FingerprintJsonMissing` | `.nix` sans JSON : le `.nix` est relu et régénéré à l'identique ; `settings.json` est recréé |
| `FingerprintNixMissing` | JSON sans `.nix` : les fichiers sont régénérés à l'identique |
| `FingerprintFutureVersion` | JSON illisible, tronqué ou d'une version future → `Degraded` ; rien n'est écrit |
| `ManagedFiles` | `Write` seulement dans `managed_files`, et tous ensemble ; aucun `AddImport` |
| `ExpectedState` | les opérations s'appliquent sans conflit d'empreinte (§5.8) |
| `Discard` | `discard()` redonne exactement l'observation chargée, y compris en `Degraded` |
| `ReadErrorDegraded` | chaque fichier lu, rendu illisible tour à tour → `Degraded` ; un rechargement qui échoue ne laisse pas l'ancien état |
| `MigrationsIdempotent` | rien sur une installation fraîche ni après migration ; `operations()` pure ; éléments facultatifs excluables |
| `LegacyFiles` | les migrations ne touchent que `legacy_files`, plus le retrait de leur import |
| `Deterministic` | deux chargements donnent la même chose, octet pour octet |
| `NoSecretLeak` | le secret saisi est dans `Contribution::secrets` ; il est absent des `Debug`, des fichiers, des actions et de la ligne JSON du plan ; le plan se décode côté helper |
| `Actions` | chaque action est acceptée par le handler du panneau ; elle est refusée sans son secret ; chaque secret est référencé par une action ; le plan est valide |

Invariants vérifiés à chaque chargement :
- `Degraded` porte au moins un problème et refuse de contribuer ;
- `has_pending_changes()` ⇔ contribution non vide ⇔ `pending_summary()` non vide.

On peut aussi utiliser la suite à la main :
`ContractSuite::new(descriptor(), backend).edit(…).run_all()`. Elle renvoie un
`Report`, que l'on affiche ou dont on appelle `assert_passed()`.
`tests/faulty_demo.rs` montre que chaque vérification détecte bien son défaut.

## 2. Doublures des ports

```rust
use glfos_panel_testkit::{NixosTree, TestPorts};
use glfos_panel_testkit::doubles::{FsCall, UpdateScenario, FakeUpdateMonitor};

let mut t = TestPorts::with_tree(&NixosTree::fresh_install());
t.updates = std::sync::Arc::new(FakeUpdateMonitor::sequence([
    UpdateScenario::RunningAutomatic,
    UpdateScenario::Idle,
]));
t.fs.deny(t.nixos("customConfig/GLF-Apps/firewall/settings.json"));
let backend = glfos_panel_firewall::backend(&t.ports());
// … puis assertions sur t.fs.calls(), t.nix.calls(), t.executor.calls()…
```

| Port | Doublure | Points utiles |
|---|---|---|
| `FileSystem` | `MemFs` | mêmes règles que l'adaptateur réel (absent = `None`, autre panne = erreur, refus des liens en écriture) ; `deny`, `fail(path, FsFault::ReadOnly)`, `fail_everything` ; `paths_read()`, `paths_written()` |
| `NixEvaluator` | `ScriptedNix` | `parse_check` par `rnix` par défaut ; `reject_parse_containing`, `on_eval(aiguille, résultat)`, `on_toplevel` ; `ScriptedNix::unavailable()` |
| `NixFormatter` | `FakeFormatter` | `absent()` (défaut), `identity()`, `with(f)` |
| `SystemUsers` | `FakeUsers` | `glfuser` (1000), `alice`, `root`, `nobody` ; `fail(err)` |
| `DesktopEnv` | `FakeDesktop` | signets et raccourcis en mémoire, idempotents |
| `UpdateMonitor` | `FakeUpdateMonitor` | `UpdateScenario::{Idle, RunningAutomatic, RunningManual, FinishedWithFailure, NeverRun, Unreadable}` ; `sequence([...])` (le dernier état est répété) |
| `Clock` | `FakeClock` | `advance`, `set`, `auto_advance(pas)` |
| `PrivilegedExecutor` | `FakeExecutor` | `succeeding()`, `exiting(HelperExit::…)`, `cancelled()`, `scripted(événements, issue)` ; garde les identifiants des secrets, jamais leur valeur |

Sur disque : `Sandbox::with_tree(&tree)` crée une racine temporaire. On passe
`sandbox.env()` (`GLFOS_CC_ROOT`) aux vrais adaptateurs ou à un binaire lancé
dans le bac à sable.

## 3. Arborescences `/etc/nixos`

- `NixosTree::fresh_install()` : installation fraîche, intégrée au testkit. Elle
  contient flake schéma 2, `configuration.nix`, `hardware-configuration.nix`,
  `customized.nix` avec une région vide, et le `customConfig/default.nix` de
  l'installeur.
- `NixosTree::migrated(&["./firewall/firewall.nix"])` : système où `./GLF-Apps`
  est déjà importé et `GLF-Apps/default.nix` déjà présent.
- `NixosTree::with_legacy_apps()?` : les cinq anciennes applications, lues dans
  le corpus de TEST-00. La liste des fichiers est dans la doc de la fonction.
- `.with_file`, `.with_corpus_file`, `.with_system_file`, `.without` et
  `.edited` complètent une arborescence.
- `tree::hand_edit::{add_comment, unrecognized, truncated}` simulent des
  modifications à la main.
- `apply_ops(&mut tree, &ops)` simule le helper. Il vérifie l'état attendu de
  **toutes** les opérations avant d'en appliquer une. Il gère `Write` et
  `Delete`, ainsi que les imports, régions et blocs via `glfos-nix`.

Le corpus est lu à l'exécution, dans `tests/corpus/` ou à l'emplacement donné
par `GLFOS_CC_CORPUS`. Tant qu'il n'est pas dans la branche (`corpus-v1`),
`corpus::require("nom du test")` saute le test avec un message.

## 4. Snapshots

```rust
glfos_panel_testkit::assert_nix_snapshot!("custom-mixed", generated_nix);
```

Les réglages communs (`snapshot::settings()`) masquent les SHA-256, les dates
et la version du générateur. Pour comparer avec l'ancienne application, après
normalisation (commentaires, indentation et lignes vides ignorés) :

```rust
use glfos_panel_testkit::snapshot::{compare_with_legacy, LegacyComparison};
let cmp = compare_with_legacy(
    "nix-firewall-mngt",
    "generate/custom-mixed.json",
    "/generated_nix",
    &nix,
)?;
assert_eq!(cmp, LegacyComparison::Same);
```

## 5. Stratégies `proptest`

`strategies::{panel_id, nixos_path, hostile_path, path_component,
mount_point, user_name, display_name, secret_id, nix_hostile_string,
printable_hostile_string}`. `nix_hostile_string` mélange du texte arbitraire
et des pièges Nix : `${`, `''`, `\`, guillemets, fins de ligne, caractères de
contrôle, Unicode bidirectionnel… `proptest` est réexporté
(`glfos_panel_testkit::proptest`).
