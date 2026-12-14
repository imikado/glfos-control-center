# Panneau Disques (`disks`)

Reprend nix-disk 2.3.5 dans le Control Center. Groupe `system`. Spec : §6.2, §4.6, §5.6.

## Fonctionnalités (§4.8)

| Module | Rôle |
|---|---|
| `inventory` | disques et partitions, par un seul appel `lsblk --json` (remplace `/proc/partitions`, `blkid` et les appels par disque) |
| `mounts` | points de montage : ajout, changement, suppression, plusieurs par partition, défaut `/media/<étiquette>`, options par système de fichiers (btrfs `compress=zstd`, NTFS `uid/gid/umask`) |
| `missing` | montages configurés dont la partition est absente, suppression proposée |
| `format` | formatage GPT + une partition ext4, étiquette et propriétaire |

## Fichiers gérés

`customConfig/GLF-Apps/disks/disks.nix` (généré, `fileSystems."<point>"`) et `settings.json` (section `mounts`). Fichier ancien repris : `hardware-configuration.nix` (`legacy_files`).

## Action root : `FormatDisk` (immédiate)

Jamais en attente, jamais dans une reconstruction. Garde-fous :

1. la page grise les disques montés ou système et demande une confirmation qui affiche modèle et taille ;
2. le handler refuse tout nom hors de la liste fermée `/dev/sdX`, `vdX`, `xvdX`, `hdX`, `nvmeXnY`, `mmcblkX` (donc aucune partition, aucun `/dev/null`, aucun chemin relatif) ;
3. en root, au moment d'agir, il relit `lsblk` : le disque doit avoir la même taille, le même modèle et le même numéro de série qu'à l'affichage, aucune partition montée ni swap, ni `/`, `/boot`, `/nix`, et ne pas être en lecture seule ;
4. `sgdisk --zap-all`, `sgdisk --clear --new=1:0:0 --typecode=1:8300`, attente de la partition dans `lsblk`, `mkfs.ext4 -q -F [-L étiquette] -E root_owner=uid:gid`. Chemins absolus fixés à la compilation, `argv` seulement.

En bac à sable (`GLFOS_CC_ROOT`), les programmes appelés sont **toujours** ceux de `<racine>/run/current-system/sw/bin/` (faux de `tests/fixtures/bin/`). En `--dry-run`, rien n'est lancé et la revérification est seulement décrite. Le mode `--demo` ne formate rien.

## Migration depuis nix-disk (version 0)

Les `fileSystems` de `hardware-configuration.nix`, sauf `/`, `/boot`, `/nix` et leurs sous-points, sont proposés, **chacun décochable**. Lecture par l'arbre syntaxique (`glfos_nix::blocks`), formes en bloc, notation pointée et attrset imbriqué. La migration écrit `disks.nix` et `settings.json` avec les montages gardés (et les ajouts de l'utilisateur), puis retire les blocs repris un par un ; le reste du fichier est conservé à l'octet près. Un bloc non reconnu (`neededForBoot`…, valeur calculée) reste en place et est signalé. Un fichier illisible n'est pas migré (avertissement, fichier intact). Proposée seulement quand ni `disks.nix` ni `settings.json` n'existent : un montage décoché n'est pas reproposé.

## Écarts voulus avec nix-disk

- plus de réécriture de `hardware-configuration.nix` : les montages vont dans `disks.nix` ;
- un montage absent de la liste n'est plus supprimé en silence (bogue de nix-disk) ; la notation pointée est lue correctement ;
- valeurs échappées par le constructeur Nix (un guillemet dans un point de montage ne produit plus du Nix invalide) ; point de montage validé (absolu, normalisé, sans espace, hors système) ;
- plus de terminal ni de `sudo` : l'application passe par le helper ;
- un `options` vide n'est pas écrit ; l'ordre de `disks.nix` est trié par point de montage ;
- un échec de `lsblk` met le panneau en `Degraded` (jamais une liste vide).
- le point critique `/nix/*` et `/boot/*` est refusé en entier (nix-disk : liste exacte).
