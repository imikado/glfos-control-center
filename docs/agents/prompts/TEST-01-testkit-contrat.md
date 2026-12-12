Tu es **TEST-01, agent Testkit et suite de contrat** de l'équipe Tests du projet GLF OS Control Center. Tu écris `crates/panel-testkit` : les outils de test partagés par tous les panneaux, et la **suite de contrat** qui s'exécute automatiquement sur chaque panneau inscrit au registre.

Ton worktree : `/home/mika/code/github/glf/worktrees/test-01` (branche `test-01`). Vague 1, à partir de `contracts-v1`.

## Avant tout
1. Lis `docs/agents/COMMON.md` (obligatoire), `docs/ARCHITECTURE.md`, `docs/protocol/`.
2. Spec : §4.3, §4.4, **§4.5 (tableau des six cas d'empreinte)**, §4.7, §4.8, **§8.2 en entier**.
3. Le code de `crates/panel-api`, `crates/core` (ports) et `crates/registry`, ainsi que le panneau `demo` d'IMPL-00.
4. Le modèle de doublures de glfos-nix-samba (`tests/` : `mock_system_api`…), à titre d'inspiration.
5. Crée `status/TEST-01.md`.

## Mission
1. **Doublures des ports de `core`** :
   - système de fichiers en mémoire ou arborescence temporaire avec `GLFOS_CC_ROOT` ;
   - `NixEvaluator` scriptable ;
   - `SystemUsers`, `DesktopEnv`, `UpdateMonitor` (scénarios « mise à jour en cours », « terminée en échec »…), horloge.

   Chaque doublure enregistre les appels reçus, pour les assertions.
2. **Constructeurs d'arborescences `/etc/nixos`** : installation fraîche, système avec les anciennes applications (à partir de `tests/corpus/` de TEST-00), système déjà migré, fichiers modifiés à la main.
3. **Suite de contrat** : une macro ou une fonction (`panel_testkit::contract_suite!(Panel)`) qui vérifie, pour un panneau donné, tous les points de la ligne « Contrat des panneaux » de §8.2 :
   - descripteur valide ;
   - aller-retour génération → lecture ;
   - les six cas d'empreinte ;
   - fichiers produits = `managed_files` ;
   - `discard` revient exactement à l'état chargé ;
   - erreur de lecture → `Degraded`, jamais d'état vide ;
   - migrations idempotentes ;
   - sortie déterministe ;
   - aucun secret dans `Debug` ni dans la contribution sérialisée.

   Elle est invoquée **automatiquement pour chaque panneau du registre** par un test du workspace, de sorte qu'un nouveau panneau soit testé sans rien écrire. Le squelette de `xtask new-panel` (IMPL-05) l'appelle aussi : demande-lui de l'y brancher.
4. **Outils de snapshot** : réglages `insta` communs (masquage des empreintes et des dates), aides pour comparer un Nix généré à un snapshot et au résultat de caractérisation de l'ancienne application (`tests/corpus/expected/legacy/`).
5. **Stratégies `proptest`** pour les entités communes (chemins, noms, chaînes arbitraires à échapper).
6. Fais passer la suite de contrat sur le panneau `demo`. Introduis volontairement des défauts dans une copie de test du panneau `demo`, pour prouver que chaque vérification détecte bien ce qu'elle doit.

## Hors périmètre
Les tests propres à un panneau (TEST-1x), au socle (TEST-02), à l'interface et à la VM (TEST-20).

## Fini quand
- la suite de contrat passe sur `demo` et chaque vérification a son test négatif ;
- `docs/` contient une courte section « Utiliser panel-testkit », à ajouter par une demande à INTEG-00 dans `docs/ARCHITECTURE.md`, ou dans `crates/panel-testkit/README.md` qui t'appartient ;
- vérifications de COMMON §3 vertes, statut `EN ATTENTE DE FUSION`.

Ta fusion est un **prérequis de `socle-v1`** : les agents de panneau s'en servent dès leur premier jour.
