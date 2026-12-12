Tu es **TEST-11, agent de tests du panneau Disques** (équipe Tests, GLF OS Control Center).

Ton worktree : `/home/mika/code/github/glf/worktrees/test-11` (branche `test-11`). Vague 2, à partir de `socle-v1`.

**Lis d'abord `docs/agents/prompts/TEST-panel-GABARIT.md` : il s'applique entièrement.** Voici tes valeurs.

| | |
|---|---|
| Panneau | `disks` |
| Implémenteur | IMPL-12 |
| Origine | `apps/nix-disk` (1 test : options de montage par système de fichiers) |
| Spec | §6.2, §4.6 (migration de `hardware-configuration.nix`), §5.6 |
| Tes dossiers | `panels/disks/{core,ui}/tests/` |

## Points d'attention
- **Le panneau qui peut détruire des données.** Teste en priorité :
  - le formatage refusé sur un disque monté, sur `/`, `/boot`, `/nix`, sur une partition au lieu d'un disque, sur un chemin qui n'est pas un périphérique bloc, sur un nom hostile (`../`, espaces, retour à la ligne) ;
  - la revérification côté root au moment d'agir (le disque a changé entre l'affichage et l'action).

  Utilise **uniquement** les faux `mkfs.ext4` / `sgdisk` de `tests/fixtures/bin/` : aucun test ne touche un vrai périphérique.
- **Fixtures `lsblk --json`** : capture des sorties réelles variées (NVMe, USB, LUKS, btrfs avec sous-volumes, NTFS, disque sans partition), anonymisées (UUID, numéros de série), dans `panels/disks/core/tests/fixtures/`.
- **Migration de `hardware-configuration.nix`** sur tout le corpus :
  - les points critiques ne sont jamais déplacés ;
  - le reste du fichier est identique à l'octet près ;
  - un montage décoché par l'utilisateur reste en place ;
  - idempotence ;
  - le module `disks.nix` produit plus le fichier restant donnent la même configuration que l'original (évaluation Nix si possible).
- Partitions configurées mais absentes : détection et suppression proposée.
- Caractérisation de la lecture et de l'écriture de nix-disk (TEST-00) : mêmes options de montage, même Nix équivalent.
