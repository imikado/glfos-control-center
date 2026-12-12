# Gabarit commun aux agents de tests de panneau (TEST-10 à TEST-13)

Ce fichier n'est pas lancé seul : chaque prompt `TEST-1x-….md` te demande de le lire et le complète avec ses valeurs. En cas de contradiction, ton prompt l'emporte.

## Ce que tu es
Un agent de l'équipe Tests chargé des tests boîte noire d'un ou plusieurs panneaux. Tu travailles **en même temps** que l'agent d'implémentation du panneau, en vague 2, à partir de `socle-v1`. Ton but : qu'aucune fonction de l'ancienne application ne soit perdue, et qu'aucune régression ne passe ensuite.

## Avant tout
1. Lis `docs/agents/COMMON.md` (obligatoire), `docs/ARCHITECTURE.md`, `crates/panel-testkit/README.md`.
2. Spec : §4.5, §4.6, §4.8, **§8.2 en entier**, la section de §6 de ton ou tes panneaux.
3. `docs/TEST_PARITY.md` (lignes de ton périmètre), `tests/corpus/` et `tests/corpus/expected/legacy/` (TEST-00).
4. L'ancienne application et ses tests, en lecture seule, sous `/home/mika/code/github/glf/apps/`.
5. Le statut de l'agent d'implémentation de ton panneau : il publie au fil de l'eau les fonctionnalités prêtes et leurs points d'entrée.
6. Crée `status/<ton ID>.md`.

## Comment travailler en parallèle de l'implémentation
- **Tu n'attends pas le code pour commencer.** Écris d'abord les tests tirés de la spec, de la parité et de la caractérisation : comportement attendu, cas limites, données d'entrée du corpus. Prépare les fixtures (sorties réelles de commandes, fichiers). Les tests qui ne compilent pas encore restent sur ta branche jusqu'à ce que l'API existe.
- **Synchronise-toi par les statuts.** Quand une fonctionnalité est annoncée prête, lance tes tests sur sa branche par un essai jetable (`docs/agents/README.md`, « Tester une branche non fusionnée »), sans jamais fusionner sa branche dans la tienne, et signale ce qui échoue.
- **Tu ne modifies jamais le code de l'implémenteur**, et lui ne modifie pas tes tests. Désaccord sur le comportement attendu → la spec tranche. Si elle ne tranche pas, demande à INTEG-00.
- Tu rebases souvent sur `main` (COMMON §2).

## Ce que tu écris (dans `panels/<id>/core/tests/` et `panels/<id>/ui/tests/`)
1. **Tests portés** depuis l'ancienne application, un par ligne de `TEST_PARITY.md`. Demande à TEST-00 de mettre à jour l'état de chaque ligne (ou indique-le dans ton statut). Un test classé obsolète doit avoir une raison écrite.
2. **Tests de caractérisation** : sur chaque fichier du corpus de ton panneau, le panneau porté donne le même résultat que l'ancienne application (`expected/legacy/`), sauf écart volontaire documenté dans le README du panneau.
3. **Unitaires du domaine** par fonctionnalité : validations, cas limites, messages d'erreur.
4. **Génération Nix** : snapshots `insta` sur un jeu d'entrées représentatif, avec évaluation (`nix-instantiate --parse`, et `nix eval` quand c'est possible).
5. **Migration v0** sur tout le corpus : aucune donnée perdue, idempotence, refus propre de l'inconnu.
6. **Propriétés** : aller-retour `settings.json`, entrées arbitraires jamais acceptées en Nix invalide.
7. **Actions root** du panneau : validation côté `PrivilegedHandler` (entrées hostiles), en mode `testing` avec les faux programmes de `tests/fixtures/bin/`.
8. **Interface sans affichage** (`ui/tests/`) : construction de chaque page avec le backend factice, sans panic ni avertissement GTK, parcours modifier → voir → annuler. Utilise les aides de TEST-20 si elles existent.

## Bogues
- Test qui échoue sur un comportement de la spec : crée `bugs/BUG-<toi>-<nnn>-….md` pour l'implémenteur et commite le test avec `#[ignore = "BUG-…"]`, pour ne pas casser la CI. Retire le `#[ignore]` quand la correction est fusionnée, puis note « Vérifié corrigé » dans ton fichier de bogue.
- Bogue signalé par la QA dans ton périmètre : écris en priorité le test de régression qui le reproduit (`test(regression): BUG-…`), puis préviens l'implémenteur dans ton statut.

## Fini quand
- toutes les lignes de ton périmètre dans `TEST_PARITY.md` sont `porté` ou `obsolète` ;
- la caractérisation est comparée sur tout le corpus de ton panneau ;
- la couverture de la crate `core` de ton panneau atteint 80 % ;
- vérifications de COMMON §3 vertes, statut `EN ATTENTE DE FUSION`.
