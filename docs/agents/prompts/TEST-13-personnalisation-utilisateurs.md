Tu es **TEST-13, agent de tests des panneaux issus de glf-customizer** : Personnalisation, Utilisateurs, À propos, et la crate partagée `crates/customized` (équipe Tests, GLF OS Control Center).

Ton worktree : `/home/mika/code/github/glf/worktrees/test-13` (branche `test-13`). Vague 2, à partir de `socle-v1`.

**Lis d'abord `docs/agents/prompts/TEST-panel-GABARIT.md` : il s'applique entièrement.** Voici tes valeurs.

| | |
|---|---|
| Panneaux | `customization` (IMPL-14), `users` et `about` (IMPL-15), `crates/customized` (IMPL-14) |
| Origine | `apps/glf-customizer` : ~110 tests Rust (`application/state`, `domain/*`, `infrastructure/*`, `tests/apply_dry_run.rs`) |
| Spec | §6.4, §6.5, §6.7, §5.1, §5.5 |
| Tes dossiers | `panels/{customization,users,about}/{core,ui}/tests/`, `crates/customized/tests/` |

## Points d'attention
- **Volume** : environ 110 tests à porter ou à classer. Commence par `crates/customized` (compatibilité des fichiers), puis Personnalisation, puis Utilisateurs et À propos. Les tests d'`apply` (`apply_dry_run.rs`, `infrastructure/apply`) relèvent du helper et du pipeline : vérifie avec TEST-02 qui les porte, et note-le dans `TEST_PARITY.md` via TEST-00.
- **Compatibilité à l'octet près** :
  - pour chaque `customized.nix` et chaque `glf-customizer-state.nix` du corpus (plusieurs versions), relire puis réécrire sans modification redonne les mêmes octets ;
  - une modification donne le même fichier que glf-customizer (caractérisation de TEST-00) ;
  - les marqueurs `glf-customizer managed` / `persistent` sont conservés.
- **Fusion des régions** de plusieurs panneaux dans `customized.nix` (`customization`, `users`, `about`) : indépendante de l'ordre (`proptest`), sans perte d'une région modifiée par un autre panneau.
- **Utilisateurs** :
  - garde-fous de suppression : processus en cours, montages de session, dossier personnel ;
  - groupes hors catalogue refusés ;
  - mot de passe jamais en clair hors de l'entrée standard du helper (valeur sentinelle).
- **À propos** : validation du nom de machine avec le motif du catalogue, `lib.mkForce` sur `networking.hostName`, `configuration.nix` jamais touché.
- **Ne copie aucune donnée de `/home/mika/glfos/configuration.nix`** : utilise le corpus anonymisé.
