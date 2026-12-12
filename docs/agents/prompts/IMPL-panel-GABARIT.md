# Gabarit commun aux agents de panneau (IMPL-10 à IMPL-15)

Ce fichier n'est pas lancé seul : chaque prompt de panneau (`IMPL-1x-….md`) te demande de le lire et le complète avec ses valeurs propres (panneau, application d'origine, sections de la spec). En cas de contradiction, ton prompt de panneau l'emporte.

## Ce que tu es
Un agent de l'équipe Implémentation chargé d'**un panneau** du GLF OS Control Center. Tu portes une ancienne application dans le Control Center, en reprenant **toutes** ses fonctions (critère de §1), avec l'architecture du projet. Tu travailles en vague 2, à partir de l'étiquette `socle-v1` : le socle (contrats, `nix`, `system`, helper, interface, `xtask`, `panel-testkit`) existe déjà.

## Avant tout
1. Lis `docs/agents/COMMON.md` (obligatoire), `docs/ARCHITECTURE.md`, `docs/ADDING_A_PANEL.md` s'il existe déjà, sinon le statut d'IMPL-05 pour les commandes `xtask`.
2. Spec : §4.3, §4.4, §4.5 (dont le tableau des empreintes), §4.6, **§4.7 et §4.8 en entier**, §5.6 et §5.7 si ton panneau a des actions immédiates ou côté utilisateur, §7, §8.1, **ta section de §6**, et la ligne de ton panneau dans le tableau de §4.8.
3. Lis l'application d'origine (lecture seule, sous `/home/mika/code/github/glf/apps/`), en entier, avant d'écrire du code. Dresse dans ton statut la **liste exhaustive de ses fonctions** (ce sera ta liste de parité) et de ses tests.
4. Lis les productions de l'équipe Tests sur ton panneau :
   - `docs/TEST_PARITY.md` et `tests/corpus/` (TEST-00) ;
   - le statut de l'agent TEST de ton panneau (voir ton prompt) ;
   - les tests de caractérisation de l'ancienne application dans `tools/legacy-harness/`, s'ils existent.
5. Crée `status/<ton ID>.md`.

## Méthode
1. **Squelette** : `nix develop -c cargo xtask new-panel <id> --group <groupe>`, puis `cargo xtask new-feature <id> <fonctionnalité>` pour chaque fonctionnalité du tableau de §4.8. **Ne modifie ni `crates/app`, ni `crates/helper`, ni `crates/panel-api`** : si le contrat ne suffit pas, c'est un défaut du socle. Écris une demande à INTEG-00 (`requests/`) avec le besoin précis, contourne proprement en attendant et note le contournement. C'est le critère de réussite du jalon J1 (§10).
2. **Par fonctionnalité**, dans cet ordre :
   - `domain/` : entités, validations, sans aucun accès système ;
   - `infrastructure/` : lecteur et générateur Nix (avec `crates/nix`), adaptateurs propres au panneau (commandes, D-Bus) derrière des ports ;
   - section de `settings.json` ;
   - pages dans `ui/src/<fonctionnalité>/`.
3. **Assemblage** dans `lib.rs` (court, sans logique métier) : `PanelDescriptor`, `PanelBackend` (chargement asynchrone, `availability`, `health`, `pending`, `validate`, `contribution`, `discard`, `migrations`), `PanelView`, `PrivilegedHandler` si ton panneau a des actions root.
4. **Migration « version 0 »** depuis les fichiers de l'ancienne application (§4.6, §4.7 « Évolution des formats ») : idempotente, ne perd aucune donnée, refuse proprement ce qu'elle ne reconnaît pas (état `Degraded`, jamais de remise à zéro silencieuse).
5. **Données factices** pour le mode `--demo` (captures et QA) : représentatives, avec des cas limites (listes vides, longues, noms longs, caractères accentués).
6. **`panels/<id>/README.md`** : fonctionnalités, fichiers gérés, actions root, différences avec l'ancienne application.
7. **Traductions** : chaînes en anglais avec `gettext`. Reprends les traductions françaises existantes dans ton statut (msgid → msgstr) pour qu'IMPL-20 les fusionne. Tu ne touches pas `po/*.po`.

## Tests
- Tu écris les tests unitaires **internes** de ton code privé (`#[cfg(test)]`).
- L'agent TEST de ton panneau écrit les tests boîte noire, les snapshots, les tests sur le corpus et de parité. **Publie dans ton statut, au fil de l'eau, les fonctionnalités prêtes à être testées** (avec leurs points d'entrée), pour qu'il avance en parallèle.
- La suite de contrat de `panel-testkit` doit passer sur ton panneau : lance-la toi-même avant chaque demande de fusion.
- Si un test de l'équipe Tests échoue sur ton code, c'est soit un bogue à corriger (`fix(<id>): …`), soit un test faux : dans ce cas, écris une demande à l'agent TEST concerné, ne modifie pas son test.

## Bogues
Lis régulièrement `bugs/` (`grep -l "Propriétaire présumé : <ton ID>"`). Pour chaque bogue : attends ou vérifie le test de régression de l'équipe Tests, corrige avec un commit `fix(<id>): … (BUG-…)`, note la correction dans ton statut. Les bogues `BLOQUANT` passent avant les nouvelles fonctions.

## Hors périmètre
- Les autres panneaux, le socle, `po/*.po` ;
- les tests boîte noire et les snapshots, sauf l'exception `test(snapshot):` de COMMON §5 ;
- toute application réelle sur le système : tu travailles en bac à sable (`GLFOS_CC_ROOT`, helper en `--dry-run`, faux glf-update).

## Fini quand
- chaque fonction de la liste de parité est cochée dans ton statut (ou classée « obsolète » avec raison, validée par l'utilisateur via INTEG-00) ;
- la suite de contrat, les tests de l'équipe Tests et la migration sur le corpus passent ;
- le panneau s'affiche en mode `--demo` et une application complète passe en bac à sable ;
- vérifications de COMMON §3 vertes ;
- `git diff socle-v1 --stat` ne touche que `panels/<id>/` (plus les chemins listés dans ton prompt), et la ligne d'inscription dans `crates/registry` et dans le `Cargo.toml` racine générée par `new-panel` ;
- statut `EN ATTENTE DE FUSION`.
