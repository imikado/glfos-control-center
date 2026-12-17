# Ajouter un panneau ou une fonctionnalité

Guide pas à pas pour un contributeur. La spécification (`docs/SPECIFICATIONS.md`)
fait foi : les paragraphes cités (§) y renvoient. Vue d'ensemble du code :
`docs/ARCHITECTURE.md`. Modèle complet et vivant : `panels/demo/` ; exemple réel
et complet : `panels/firewall/`.

Toutes les commandes passent par l'environnement Nix du dépôt :

```
nix develop -c cargo xtask <commande>
```

(dans un `nix develop` ouvert, `cargo xtask <commande>` suffit).

## 1. Fonctionnalité ou nouveau panneau ?

| Créer un **nouveau panneau** quand… | Ajouter une **fonctionnalité** à un panneau existant quand… |
|---|---|
| Il s'agit d'un autre élément du système, que l'utilisateur cherche sous son propre nom (« Imprimantes », « Bluetooth », « Sauvegardes ») | Il s'agit d'un aspect d'un élément déjà couvert (« limitation par IP » pour le pare-feu) |
| Il produit ses propres fichiers Nix ou pilote un autre service | Il écrit dans les mêmes fichiers que le panneau |
| Il peut être absent sur certaines machines (`availability`) indépendamment des autres | Il n'a de sens qu'avec le reste du panneau |

Un panneau n'écrit que son métier, son générateur Nix et ses pages. Ajouter un
panneau ne touche ni à `crates/app` (fenêtre), ni à `crates/helper`, ni au
pipeline, ni à la policy polkit, ni à `customConfig/default.nix` (§4.7). Si une
de ces modifications semble nécessaire, c'est un manque du socle : ouvrir une
demande (`docs/agents/templates/request.md`) au lieu de contourner.

## 2. Les trois commandes

| Commande | Effet |
|---|---|
| `cargo xtask new-panel <id> --group <system\|network\|hardware>` | Génère `panels/<id>/` (`core/`, `ui/`, `data/`, `README.md`), avec une première fonctionnalité `global`, et l'inscrit : membres et dépendances du workspace (`Cargo.toml`), feature et dépendance dans `crates/registry` et `crates/registry/views`, ligne de `crates/registry/src/panels.rs`. Idempotente ; n'écrase jamais un fichier qu'elle n'a pas généré. |
| `cargo xtask new-feature <panneau> <fonctionnalité>` | Crée `core/src/<f>/{domain,infrastructure}/` et `ui/src/<f>/` avec un test de fumée, et déclare la fonctionnalité dans `lib.rs` (champs `Features`, repères `// xtask:…`) et dans la page d'accueil du panneau. |
| `cargo xtask check-architecture` | Garde-fous de §4.7 et §4.8 : aucune crate GTK sous le helper ni sous un `core` ; aucun panneau ne dépend d'un autre ; une crate `ui` n'est utilisée que par `registry-views` ; pas d'accès direct entre fonctionnalités ; domaine sans E/S. |

Les autres commandes utiles : `cargo xtask desktop` (un `.desktop` par panneau),
`cargo xtask i18n` (chaînes à traduire), `cargo xtask coverage` (couverture,
80 % minimum sur les crates `core`).

L'identifiant du panneau est aussi le nom du dossier `customConfig/GLF-Apps/<id>/`.
Il est en minuscules, avec des tirets (`network-shares`).

## 3. Créer un panneau : pas à pas

```
cargo xtask new-panel imprimantes --group hardware
cargo build
cargo test -p glfos-panel-imprimantes -p glfos-panel-imprimantes-ui
cargo xtask check-architecture
```

Le squelette compile, passe ses tests de fumée et apparaît dans la barre latérale
(`glfos-control-center --demo --panel imprimantes`). Il reste à écrire, dans cet
ordre :

1. **Le descripteur** (`core/src/lib.rs`, `DESCRIPTOR`) : titre (msgid anglais),
   icône, groupe, ordre, mots-clés (msgids anglais), `managed_files`,
   `legacy_files` (anciens fichiers que les migrations peuvent supprimer),
   `data_version`. Le fragment `.desktop` du panneau est `data/panel.desktop`.
2. **Les fonctionnalités**, une par module (§4.8) : entités, validation et cas
   d'usage dans `core/src/<f>/domain/` (aucune E/S : ni `std::fs`, ni
   `std::process`), adaptateurs dans `core/src/<f>/infrastructure/`. Ce qui est
   partagé entre fonctionnalités va dans `core/src/shared/`.
3. **Les données et le Nix** (voir §5) : `core/src/nix/`.
4. **Les pages** (`ui/src/<f>/`) avec les widgets de `crates/ui-kit` ; la vue
   n'appelle que les cas d'usage du backend, jamais les adaptateurs.
5. **Si besoin**, des actions root et des migrations (§4 et §6).
6. **Le README du panneau** : chaque rubrique du modèle est remplie (rôle,
   fonctionnalités, fichiers gérés, module généré, mode de reconstruction,
   actions root, migration « version 0 », mode `--demo`).

### Le contrat `panel-api` en bref

`lib.rs` du `core` assemble les fonctionnalités et implémente `PanelBackend`
(§4.3) ; il ne contient pas de logique métier. Les quatre conventions du
registre, vérifiées à la compilation par la macro `glfos_panels!` :

| Dans la crate `core` | Dans la crate `ui` |
|---|---|
| `pub fn descriptor() -> &'static PanelDescriptor` | `pub fn view(Rc<RefCell<Backend>>) -> Box<dyn PanelView>` |
| `pub type Backend` ; `pub fn backend(&Ports) -> Backend` | |
| `pub fn privileged_handler() -> Option<Box<dyn PrivilegedHandler>>` | |

Règles du contrat à retenir :

- le chargement est asynchrone : `load_job()` lit les fichiers hors du thread GTK
  et renvoie des données, `on_loaded()` les intègre ; une lecture en échec donne
  `Degraded`, **jamais un état vide** ;
- `contribution()` renvoie les opérations sur fichiers (`FileOp::Write`, `Delete`,
  `EditRegion`, `AddImport`…), les actions root, le mode de reconstruction
  (`None`, `Switch`, `Boot`) et les secrets ; chaque opération porte l'empreinte
  du fichier tel qu'il a été lu (détection d'une modification concurrente) ;
- `discard()` revient exactement à l'état chargé, sans E/S ;
- un panneau à réglages immédiats (Processeur, Disques pour le formatage) ne
  met rien en attente : il passe par ses propres ports ou par une action root
  `Immediate`.

## 4. Actions root

Un panneau qui doit faire quelque chose en root (poser un mot de passe, formater
un disque) implémente `PrivilegedHandler` et ses `PrivilegedAction`
(modèle : `panels/demo/core/src/privileged.rs`).

- Le handler **désérialise et valide** l'action ; tout ce qui n'est pas reconnu
  est refusé. Le helper revalide tout en root (liste fermée) : il n'exécute que
  le code des handlers compilés avec lui.
- Une action a une phase : `BeforeRebuild`, `AfterRebuild` ou `Immediate`, et
  une description pour le journal.
- Les secrets saisis dans le panneau sont déclarés dans la `Contribution` et
  référencés par identifiant dans l'action ; ils ne sont jamais dans le plan
  (`docs/protocol/secrets.md`) ni dans `Debug`, ni dans les journaux. La suite
  de contrat vérifie ce point (`NoSecretLeak`).
- Ajouter une action ne modifie ni le helper ni la policy polkit.
- Tests : le handler se teste avec une fausse racine (`RootSystem` factice, voir
  les tests de `demo/core/src/privileged.rs`), y compris les refus.

## 5. Données : `settings.json`, `.nix` et empreintes

Chaque panneau qui génère du Nix écrit dans `customConfig/GLF-Apps/<id>/` :

```json
{
  "panel": "firewall",
  "data_version": 1,
  "generated": { "firewall.nix": { "sha256": "9f2c…", "generator": "glfos-control-center 1.0.0" } },
  "settings": {
    "rules":      { "enable": true, "items": [ … ] },
    "presets":    { "applied": [ … ] },
    "interfaces": { "trusted": [ … ] }
  }
}
```

- `settings.json` est la source de vérité ; le `.nix` est généré, de façon
  **déterministe** (même entrée, même fichier, octet pour octet : ordre des
  clés stable, chaînes échappées par le constructeur de `crates/nix`, jamais par
  concaténation).
- **Une section par fonctionnalité**, du nom de son module : une fonctionnalité
  change son format sans toucher aux autres.
- À l'écriture, l'empreinte SHA-256 du `.nix` est enregistrée dans `generated`.
  Au chargement, le panneau compare l'empreinte du `.nix` présent :

  | Situation | Comportement |
  |---|---|
  | identique | `settings.json` seul, le `.nix` n'est pas relu |
  | `.nix` modifié à la main, reconnu | modifications reprises et signalées par `health()`, `.nix` régénéré à la prochaine application |
  | `.nix` modifié, non reconnu | `Degraded` : rien n'est écrasé |
  | `.nix` présent, JSON absent | relecture du `.nix` (même chemin que la migration « version 0 ») |
  | JSON présent, `.nix` absent | `.nix` régénéré, signalé dans le résumé |
  | JSON illisible ou `data_version` plus récente | `Degraded`, jamais réécrit dans un format ancien |

  C'est pourquoi un panneau fournit **un lecteur de ses propres `.nix`**
  (`core/src/nix/`, par l'arbre syntaxique, jamais par expression régulière) :
  il sert à la migration et à la reprise des modifications à la main.
- Les réglages libres de l'utilisateur vont dans `customConfig/default.nix`, pas
  dans les fichiers générés (les messages le lui disent).
- Le module généré peut déclarer `{ config, lib, pkgs, pkgs-unstable, ... }:` ;
  s'en tenir à `pkgs` sauf besoin réel.
- **Données factices** : `core/src/files.rs` (`demo_snapshot`) fournit les
  fichiers du mode `--demo`, lus par les mêmes cas d'usage que sur un vrai
  système. Elles servent aux tests, à la revue et aux captures
  (`tools/screenshots/`) : les rendre variées (cas limites, accents, noms longs).
- Quand le format change : incrémenter `data_version` et fournir une
  `Migration` depuis la version précédente (§7).

## 6. Migrations

La reprise des fichiers d'une ancienne application est la migration « version 0 »
du panneau ; un changement de format ultérieur est une migration comme les autres.
Le trait `Migration` (`crates/panel-api/src/migration.rs`) : `id`, `source_version`,
`target_version`, `describe`, `items`, `operations`.

- `operations` est **idempotente** : sur un système déjà migré, aucune opération.
- Une lecture impossible est une erreur, **jamais une reprise sur une
  configuration vide** ; le fichier ancien est alors laissé en place.
- Les fichiers que la migration supprime ou modifie sont déclarés dans
  `legacy_files` du descripteur (liste blanche « migration » du helper).
- Exposées par `PanelBackend::migrations()`, elles apparaissent dans le résumé des
  changements et suivent le même pipeline (même retour arrière).

## 7. Tests attendus

| Niveau | Où | Ce qui est attendu |
|---|---|---|
| Tests de fumée | `core/src/tests.rs`, `core/src/<f>/mod.rs` | Générés par xtask ; ils doivent rester verts |
| Domaine | tests du module, ou `core/tests/<f>/` | Entités, validations, cas d'usage, avec les doublures de `panel-testkit` (aucune E/S réelle) |
| **Suite de contrat** | `core/tests/contract.rs` | `glfos_panel_testkit::ContractSuite::new(descriptor, backend)` puis `.handler(…)`, `.edit(…)` (une modification pour rendre le panneau « en attente »), `.legacy(nom, arbre)` (migrations), `.run_all()` puis `report.assert_passed()`. Elle vérifie : descripteur valide, génération puis relecture identiques, les six cas d'empreinte, fichiers produits = `managed_files`, `discard`, erreur de lecture = `Degraded`, secrets absents des journaux |
| Snapshots | `core/tests/snapshots/` (`insta`) | Le Nix généré pour un jeu d'entrées représentatif (voir `panels/firewall/core/tests/snapshots/`) : toute modification du Nix apparaît en revue |
| Propriétés | `core/tests/*.rs` (`proptest`) | Aller-retour `settings.json` → entités → `settings.json` ; aucune saisie ne produit du Nix invalide ni une injection |
| Corpus réel | `tests/corpus/` | Chaque migration est testée sur des fichiers réels anonymisés (voir `tests/corpus/README.md`) |
| Interface | `ui/` | La vue se construit avec un backend factice sans panique ni avertissement GTK |

Règle générale : toute correction de bogue est livrée avec un test qui la
reproduit. Les tests du panneau vont dans `core/tests/` ; les valeurs attendues
ne sont jamais recopiées de la sortie du code testé sans relecture.

## 8. Traductions et captures

- Textes source **en anglais**, appelés par `gettext("…")` (`gettextrs`), dans le
  domaine unique `glfos-control-center`. Titre et mots-clés du descripteur sont
  des msgids anglais : `cargo xtask i18n` les extrait aussi.
- Les messages produits par le `core` (erreurs de validation, remarques de
  `health()`) sont des **littéraux anglais** que l'interface traduit à
  l'exécution avec `gettext(&message)`. `xgettext` ne les voit pas : ajouter
  chacun dans `crates/app/src/domain_messages.rs` (`gettext("…")`) pour qu'il
  soit extrait. Un message construit avec `format!` n'est pas traduisible par
  msgid : préférer un message fixe et mettre la valeur dans le détail.
- Après un changement de texte : `cargo xtask i18n`, puis `po/update-po.sh`,
  puis compléter `po/fr.po` (zéro chaîne non traduite exigé).
- Aucune chaîne française en dur dans le code, hors données factices.
- Captures : `tools/screenshots/take-screenshots.sh` parcourt le registre en mode
  `--demo` ; ajouter un panneau suffit.

## 9. Exemple complet : une fonctionnalité du pare-feu

Faire évoluer une fonctionnalité existante, ici « décrire chaque règle par un
commentaire » dans `rules` (le principe est le même pour toute évolution ;
rien d'autre que le pare-feu ne change).

1. **Domaine** : `panels/firewall/core/src/shared/mod.rs` (entité `Rule`, champ
   `comment`) et `core/src/rules/domain/mod.rs` (validation : longueur, pas de
   caractère de contrôle, avec un message fixe ajouté à `domain_messages.rs`).
   Test unitaire de la validation.
2. **Données et Nix** : `core/src/nix/mod.rs` : le champ est écrit dans la
   section `rules` de `settings.json` (valeur par défaut à la lecture pour les
   anciens fichiers) et, si la valeur compte pour NixOS, dans le `.nix`
   généré ; `core/src/nix/reader.rs` relit le nouveau champ. Snapshots
   (`core/tests/snapshots/`) mis à jour : le diff est relu en revue.
3. **Migration** : si un ancien `settings.json` ne peut pas être lu tel quel,
   `data_version` + 1 dans `DESCRIPTOR` et une `Migration` depuis la version
   précédente (`core/src/migration.rs`). Un champ facultatif avec valeur par
   défaut ne demande pas de migration.
4. **Interface** : `panels/firewall/ui/src/rules/edit.rs` : la ligne de saisie
   dans la page d'édition d'une règle ; la validation affiche le message sous la
   ligne.
5. **Contrat et captures** : `core/tests/contract.rs` doit rester vert sans
   changement ; mettre à jour les données factices (`core/src/files.rs`) pour
   que le nouveau champ soit visible dans les captures.
6. **Traductions** : `cargo xtask i18n`, `po/update-po.sh`, traduction de
   `po/fr.po`.
7. **Vérifications** : voir §10.

Les presets, les interfaces de confiance et les autres panneaux ne changent pas.
Pour une **nouvelle fonctionnalité** du pare-feu (par exemple « zones »),
`cargo xtask new-feature firewall zones` crée le squelette, puis les mêmes
étapes s'appliquent.

## 10. Liste de vérification de la revue

Dans le worktree, avant de proposer le travail :

```
nix develop -c cargo fmt --all --check
nix develop -c cargo clippy --workspace --all-targets -- -D warnings
nix develop -c cargo test --workspace
nix develop -c cargo xtask check-architecture
nix develop -c cargo xtask i18n && nix develop -c po/update-po.sh   # fr.po : 0 non traduit
```

Et à la relecture :

- [ ] `README.md` du panneau rempli (toutes les rubriques) ;
- [ ] fichiers gérés et anciens fichiers déclarés dans le descripteur ;
- [ ] suite de contrat verte, snapshots du Nix relus ;
- [ ] aucune E/S dans `domain/`, aucun accès direct entre fonctionnalités ;
- [ ] erreurs de lecture : `Degraded`, jamais un état vide ;
- [ ] chaînes traduisibles, `po/fr.po` complet ;
- [ ] données factices variées, captures prises avec `--demo` ;
- [ ] pas de secret dans les journaux ni dans `Debug`.

## Points ouverts (décisions de l'utilisateur)

- **TODO Q4** : `customConfig/GLF-Apps/default.nix` (index des modules) ne liste
  aujourd'hui que les modules qui **existent** après le plan ; la spec (§4.6) dit
  « tous les panneaux compilés, éventuellement vides ». Cela ne change rien pour
  l'ajout d'un panneau (aucune action à faire dans les deux cas), mais ce guide
  suivra la décision.
