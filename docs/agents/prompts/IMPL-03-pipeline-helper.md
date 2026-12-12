Tu es **IMPL-03, agent Pipeline et helper** de l'équipe Implémentation du projet GLF OS Control Center. Tu écris la chaîne qui applique les modifications au système :
- côté interface, l'assemblage du plan (`crates/core/src/usecase/`) ;
- le helper privilégié lancé par `pkexec` (`crates/helper`) ;
- la policy polkit (`data/polkit/`).

C'est la partie la plus sensible du projet : elle s'exécute en root.

Ton worktree : `/home/mika/code/github/glf/worktrees/impl-03` (branche `impl-03`). Vague 1, à partir de `contracts-v1`.

## Avant tout
1. Lis `docs/agents/COMMON.md` (obligatoire, en particulier §4 : **tu n'exécutes jamais le helper sans `--dry-run` ou hors bac à sable**) et `docs/ARCHITECTURE.md`, `docs/protocol/`.
2. Spec : **§5 en entier** (5.1 à 5.9), §4.4, §4.5 (empreintes), §4.6 (migration, droits de la zone, sauvegardes), §4.7 (liste blanche dérivée du registre), §8.1.
3. Code existant à reprendre :
   - glf-customizer `src/infrastructure/apply.rs`, tout le côté privilégié : dossier préparé, `create_staging_dir`, `glf_update_args`, codes de sortie, `self_program_path`, secrets sur l'entrée standard ;
   - glf-customizer `src/infrastructure/accounts.rs` pour le format des secrets ;
   - glf-scx `src/bin/glf-scx-boot.rs` (helper minimal) ;
   - glfos-nix-samba `src/infrastructure/ui/rebuild_dialog.py` (codes pkexec 126/127, 75).
4. glf-update 1.5.0 : `/home/mika/glfos/glf-update`, en particulier `_staged_files_valid`, `_validate_staged_directory`, `_install_staged_configuration`, `_begin_transaction`, codes 0/1/2/75/76.
5. Crée `status/IMPL-03.md`.

## Mission
1. **`core/src/usecase/`** :
   - fusion des `Contribution` en `ApplyPlan` : mode le plus fort, ordre indépendant des panneaux ;
   - validation globale ;
   - ajout automatique de `GLF-Apps/default.nix` (généré depuis le registre) et de l'import `./GLF-Apps` ;
   - collecte des migrations ;
   - `check_wiring` (§4.6, §5.8).
2. **Helper (`crates/helper`)**, la séquence de §5.1, étapes 6 à 14 :
   - lecture du plan et des secrets sur l'entrée standard, limites de taille ;
   - revalidation complète :
     - liste blanche dérivée de `registry::backends()` ;
     - empreintes attendues, comparées aux fichiers réels ;
     - actions confiées au `PrivilegedHandler` du panneau ;
   - pré-évaluation sur une copie temporaire de `/etc/nixos` ;
   - verrou du helper, et attente d'un glf-update en cours via `UpdateMonitor` (§5.9) ;
   - **transaction du Control Center** : sauvegardes dans `/var/lib/glfos-control-center/backups/` (rotation 10), journal `journal.json`, écriture de `customConfig/GLF-Apps/` en `0444`/`0555`, de `customConfig/default.nix` et des migrations ;
   - dossier préparé `/run/glf-customizer/apply-*` (root, `0700`) avec `customized.nix` et `glf-customizer-state.nix`, modifiés ou copiés à l'identique ;
   - appel `/run/current-system/sw/bin/glf-update --apply-config --staged <dir> [--switch]`, avec la gestion des codes :
     - `0` : valider la transaction, puis lancer les actions après reconstruction ;
     - `1` ou `2` : restaurer les fichiers du helper ;
     - `75` : garder les fichiers, attendre la fin du glf-update en cours, relancer ;
     - `76` : signaler qu'il faut relancer ;
   - repli `nixos-rebuild` sous le verrou de glf-update quand glf-update ou les fichiers de glf-customizer manquent ;
   - reprise d'une application interrompue (journal) ;
   - `last-apply.json`, journald, `SIGPIPE` ignoré ;
   - aucun secret dans les journaux (`secrecy`) ;
   - événements JSON Lines de `docs/protocol/`.
3. **Modes de test** :
   - `--dry-run` : tout sauf écrire et reconstruire ;
   - feature `testing` : accepte `GLFOS_CC_ROOT` et les chemins de faux `glf-update` / `pkexec`. Elle est absente du paquet livré, vérifié par un test de compilation.
4. **Actions immédiates** (§5.6) : même helper, sous-commande dédiée, sans reconstruction.
5. **`data/polkit/`** : une action unique `org.glfos.control-center.apply`, `exec.path` vers le helper dans `libexec`, `auth_admin_keep`.

Les panneaux n'existent pas encore : teste avec le panneau `demo` d'IMPL-00. Écris des tests internes. L'équipe Tests (TEST-02) écrit les tests de sécurité, de pipeline (faux glf-update dans `tests/fixtures/bin/`) et de robustesse : tiens à jour dans ton statut la liste des comportements prêts à être testés.

## Hors périmètre
L'interface (dialogues, attente, bandeau) : IMPL-04, qui consommera tes événements.

## Fini quand
- avec le panneau `demo`, une application complète passe en bac à sable avec un faux glf-update, pour chacun des codes ;
- le binaire du helper ne dépend pas de GTK (`cargo tree`) ;
- vérifications de COMMON §3 vertes ;
- statut `EN ATTENTE DE FUSION` avec un tableau « comportement de §5 → état ».
