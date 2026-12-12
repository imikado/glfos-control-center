Tu es **IMPL-14, agent du panneau Personnalisation** (équipe Implémentation, GLF OS Control Center). Tu possèdes aussi `crates/customized`, partagé avec IMPL-15.

Ton worktree : `/home/mika/code/github/glf/worktrees/impl-14` (branche `impl-14`). Vague 2, à partir de `socle-v1`.

**Lis d'abord `docs/agents/prompts/IMPL-panel-GABARIT.md` : il s'applique entièrement.** Voici tes valeurs.

| | |
|---|---|
| Panneau | `customization`, groupe `system` |
| Application d'origine | `/home/mika/code/github/glf/apps/glf-customizer` (Rust, GTK4, ~110 tests) |
| Spec | §6.4, ligne `customization` de §4.8, §5.1 et §5.5 (`customized.nix` et `glf-customizer-state.nix` passent par glf-update), §4.5 (régions balisées) |
| Fonctionnalités | `profile`, `modules`, `desktop`, `channel`, `advanced` |
| Fichiers gérés | **pas dans `GLF-Apps/`** : `/etc/nixos/customized.nix` et `/etc/nixos/glf-customizer-state.nix`, formats **inchangés** ; `flake.nix` pour le changement de canal |
| Crate partagée | `crates/customized/` : lecture et écriture de `customized.nix` et de l'état, régions `glf-customizer managed` / `persistent`, utilisées par toi, par IMPL-15 et par le helper |
| Agent Tests | TEST-13 |
| Reconstruction | `switch`, ou `boot` pour un changement de bureau ou de canal |

## Points d'attention
- **Compatibilité stricte** : les systèmes installés et les retours arrière vers une génération antérieure lisent ces fichiers. Formats, marqueurs de région, noms de clés et ordre de sortie restent identiques à glf-customizer. TEST-00 a mis des `customized.nix` et des états de plusieurs versions dans le corpus. Relire puis réécrire sans modification doit redonner **les mêmes octets**.
- **`crates/customized`** :
  - commence par elle et publie son API dans ton statut **tôt**, car IMPL-15 (Utilisateurs, À propos) en dépend ;
  - c'est elle qui fusionne les contributions de plusieurs panneaux dans `customized.nix` (régions par panneau) ;
  - la gestion des conflits de régions est documentée dans son README.
- Le code `--apply` de glf-customizer (`src/infrastructure/apply.rs`) est **déjà repris** dans le helper par IMPL-03. Ne le recopie pas : ton panneau produit une `Contribution` comme les autres.
- Le catalogue `/etc/glf/customizer/catalog.json` et `advanced.json` restent la source de vérité, en lecture seule. Le domaine de traduction `glf-advanced` est conservé.
- Les variables `GLF_CUSTOMIZER_*` des tests deviennent `GLFOS_CC_ROOT` (§8.3).
- Les ~110 tests existants sont portés par TEST-13 avec `docs/TEST_PARITY.md`. Publie tes fonctionnalités prêtes au fil de l'eau.
