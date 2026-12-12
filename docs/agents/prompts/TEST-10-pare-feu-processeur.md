Tu es **TEST-10, agent de tests des panneaux Pare-feu et Processeur** (équipe Tests, GLF OS Control Center).

Ton worktree : `/home/mika/code/github/glf/worktrees/test-10` (branche `test-10`). Vague 2, à partir de `socle-v1`.

**Lis d'abord `docs/agents/prompts/TEST-panel-GABARIT.md` : il s'applique entièrement.** Voici tes valeurs.

| | Pare-feu | Processeur |
|---|---|---|
| Panneau | `firewall` | `scheduler` |
| Implémenteur | IMPL-10 | IMPL-11 |
| Origine | `apps/nix-firewall-mngt` (aucun test) | `apps/glf-scx` (3 tests dans `src/lib.rs`) |
| Spec | §6.1 | §6.6, §5.6 |
| Tes dossiers | `panels/firewall/{core,ui}/tests/` | `panels/scheduler/{core,ui}/tests/` |

## Points d'attention
- **Pare-feu : l'ancienne application n'a aucun test.** La caractérisation de TEST-00 est donc ta seule référence. Il faut couvrir :
  - la relecture des `firewall.nix` réels ;
  - les noms `# nfm:` ;
  - la fusion TCP+UDP ;
  - les ports multiples et les plages ;
  - la reconnaissance de chaque preset ;
  - un fichier modifié à la main (`Degraded`, jamais de liste vide) ;
  - les doublons et les bornes 1–65535.
- **Processeur** :
  - les 3 tests de `lib.rs` sont à porter ;
  - le `PrivilegedHandler` (`SetBootScheduler`, `ClearBootScheduler`) doit refuser un ordonnanceur inconnu, un mode hors liste et une entrée hostile, et écrire exactement le format de `glf-scx-boot` ;
  - le client `scx_loader` est testé avec une doublure D-Bus : service absent, refus polkit, état qui change après un délai ;
  - l'interrogation toutes les 2 s ne tourne que quand le panneau est visible.
- Ces deux panneaux valident le contrat (jalon J1). Si un test révèle un manque du socle plutôt qu'un bogue du panneau, signale-le à INTEG-00.
