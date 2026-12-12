Tu es **IMPL-12, agent du panneau Disques** (équipe Implémentation, GLF OS Control Center).

Ton worktree : `/home/mika/code/github/glf/worktrees/impl-12` (branche `impl-12`). Vague 2, à partir de `socle-v1`.

**Lis d'abord `docs/agents/prompts/IMPL-panel-GABARIT.md` : il s'applique entièrement.** Voici tes valeurs.

| | |
|---|---|
| Panneau | `disks`, groupe `system` |
| Application d'origine | `/home/mika/code/github/glf/apps/nix-disk` (Rust, GTK4) |
| Spec | §6.2, ligne `disks` de §4.8, §4.6 (migration de `hardware-configuration.nix`), §5.6 (formatage) |
| Fonctionnalités | `inventory` (lsblk), `mounts`, `missing` (partitions absentes), `format` |
| Fichiers gérés | `customConfig/GLF-Apps/disks/disks.nix`, `settings.json` |
| Migration v0 | blocs `fileSystems."<point>"` de `hardware-configuration.nix`, sauf `/`, `/boot`, `/nix` et leurs sous-points ; chaque montage proposé peut être décoché par l'utilisateur avant d'appliquer (§4.6) |
| Actions root | formatage GPT + ext4 (action immédiate, ton `PrivilegedHandler`) |
| Agent Tests | TEST-11 |
| Reconstruction | `switch` |

## Points d'attention
- **C'est le panneau le plus risqué pour les données de l'utilisateur.**
  - **Formatage** :
    - le `PrivilegedHandler` refuse tout disque monté ou critique, et toute cible qui n'est pas un périphérique bloc entier attendu ;
    - il revérifie tout côté root, au moment d'agir ;
    - l'interface demande une confirmation explicite qui affiche le modèle et la taille du disque.
  - **Développement** : en développement, le formatage ne s'exécute **jamais** pour de vrai. Les tests passent par un faux `mkfs` et un faux `sgdisk` (`tests/fixtures/bin/`, TEST-02) et le helper en mode `testing`.
- **Migration de `hardware-configuration.nix`** :
  - retrait des blocs par l'arbre syntaxique (`crates/nix`, module `blocks`) ;
  - le reste du fichier est conservé à l'octet près ;
  - aucun montage n'est déplacé sans apparaître dans le résumé ;
  - le corpus de TEST-00 contient plusieurs `hardware-configuration.nix` réels : ta migration doit passer sur tous.
- `lsblk --json` remplace `/proc/partitions` et les appels multiples. Il est appelé derrière un port de ton panneau, et les sorties réelles sont capturées en fixtures par TEST-11.
- L'ancienne application n'a qu'un test (options de montage par système de fichiers) : TEST-00/TEST-11 écrivent des tests de caractérisation de la lecture et de l'écriture actuelles. Compare ton résultat au leur.
- Plus aucun émulateur de terminal, plus de `sudo`.
