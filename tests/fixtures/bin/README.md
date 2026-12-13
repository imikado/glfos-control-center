# Faux programmes système pour les tests

Propriétaire : TEST-02. Ces scripts remplacent les programmes système dans les
tests du pipeline et des panneaux. **Aucun ne touche au vrai système** : ils
n'écrivent que sous `$GLFOS_CC_ROOT` (bac à sable), et ceux qui simulent un
disque (`mkfs.ext4`, `sgdisk`) ou un service (`systemctl`) n'ouvrent aucun
périphérique ni aucun bus.

Usage conseillé : **copier** le script voulu dans le dossier `bin/` du bac à
sable, puis le désigner par son chemin absolu (`SystemPaths::glf_update`,
`GLFOS_CC_GLF_UPDATE`, `GLFOS_CC_PKEXEC`, `GLFOS_CC_NIXOS_REBUILD`…). Chaque
script se configure par variables d'environnement, ou, si l'appelant vide
l'environnement (vrai `pkexec`, helper), par un fichier `fake-<nom>.env` posé
**à côté du script**, au format shell (`FAKE_GLF_UPDATE_CODE=1`). Les journaux
d'appel permettent de vérifier les arguments reçus.

## `glf-update` (glf-update 1.5.0)

Reproduit l'ordre des contrôles du vrai `/run/current-system/sw/bin/glf-update`
(`/home/mika/glfos/glf-update`) :

1. `--capabilities` → `apply-config=1` (ou `FAKE_GLF_UPDATE_CAPABILITIES`), code 0 ;
2. arguments invalides (`--staged` sans `--apply-config`, argument inconnu) → code `2` ;
3. `--apply-config --staged DIR` : contrôle du dossier préparé, **copie fidèle de
   `_validate_staged_directory`** (racine `$GLFOS_CC_ROOT/run/glf-customizer`,
   enfant direct, sans lien, racine non inscriptible par le groupe et les autres,
   dossier `0700`, seuls `customized.nix` et `glf-customizer-state.nix`
   (obligatoires) et `flake.nix` acceptés, fichiers ordinaires du bon
   propriétaire) → code `2` sinon. Le propriétaire attendu est l'utilisateur
   courant (`FAKE_GLF_UPDATE_OWNER_UID` pour un autre) au lieu de root ;
4. **vrai `flock` non bloquant** sur `$GLFOS_CC_ROOT/run/lock/glf-update.lock`
   (`FAKE_GLF_UPDATE_LOCK`) → code `75` s'il est tenu ;
5. transaction interrompue par un plantage précédent (`crash`) : restaurée, puis
   code `76` en `--apply-config` ;
6. installation des fichiers préparés dans `$GLFOS_CC_ROOT/etc/nixos`
   (`mktemp` + `mv -T`, mode `0644`), « reconstruction », puis :
   - code `0` : fichiers gardés, `var/lib/glfos/last-rebuild-status` = `ok|…` ;
   - autre code : ses fichiers sont restaurés (comme la transaction du vrai),
     `last-rebuild-status` = `failed|…`.

Le dossier préparé n'est supprimé qu'au code `76`, comme le vrai.

| Variable | Effet |
|---|---|
| `GLFOS_CC_ROOT` | racine du bac à sable (**obligatoire** sauf pour `--capabilities`) |
| `FAKE_GLF_UPDATE_CODE` | `0`, `1`, `2`, `75`, `76`, n'importe quel code, ou `crash` (SIGKILL après installation, sans restauration), `cut` (stdout/stderr fermés en cours de route, puis code 0), `hang` (ne se termine pas ; écrit `pid N` dans le journal des appels, puis `exec sleep` en gardant le verrou) |
| `FAKE_GLF_UPDATE_CODES_FILE` | un code par ligne, une ligne consommée par appel (prioritaire) : `75` puis `0` pour « occupé puis succès » |
| `FAKE_GLF_UPDATE_SLEEP` | secondes d'attente **verrou tenu** (simule une mise à jour en cours) |
| `FAKE_GLF_UPDATE_LOCK` | autre fichier verrou |
| `FAKE_GLF_UPDATE_STAGED_ROOT` | autre racine de dossiers préparés |
| `FAKE_GLF_UPDATE_OWNER_UID` | propriétaire attendu des dossiers préparés |
| `FAKE_GLF_UPDATE_LOG` | journal des appels (défaut `$GLFOS_CC_ROOT/fake-glf-update.calls`) : lignes `args …`, `staged <fichiers>`, `code …`, `result …` |
| `FAKE_GLF_UPDATE_CONF` | fichier de configuration (défaut `fake-glf-update.env` à côté du script) |

Simuler une mise à jour automatique en cours (verrou tenu 5 s) :
`GLFOS_CC_ROOT=$R FAKE_GLF_UPDATE_SLEEP=5 glf-update &` (sans `--apply-config`),
ou depuis Rust un vrai `flock` sur le fichier verrou.

## `pkexec`

`pkexec [--disable-internal-agent] <programme absolu> [arguments…]`

| Variable | Effet |
|---|---|
| `FAKE_PKEXEC_CODE=126` / `127` | authentification refusée / annulée : rien n'est lancé, l'entrée standard n'est pas lue |
| (absente) | le programme est exécuté (`exec`), entrée standard comprise ; chemin relatif ou non exécutable → `127` |
| `FAKE_PKEXEC_CLEAR_ENV=1` | environnement vidé comme le vrai pkexec, sauf `GLFOS_CC_*`, `FAKE_*` et `PATH` (`FAKE_PKEXEC_PATH`, défaut : celui de l'appelant, `/usr/bin` n'existant pas sous NixOS) |
| `FAKE_PKEXEC_LOG` | journal des lignes de commande (contrôle : aucun secret en argument) |

## `nixos-rebuild`

Accepte `switch|boot|test|build|dry-build|dry-activate …`, n'évalue rien.
`FAKE_NIXOS_REBUILD_CODE`, `FAKE_NIXOS_REBUILD_CODES_FILE`, `FAKE_NIXOS_REBUILD_SLEEP`,
journal `FAKE_NIXOS_REBUILD_LOG` (défaut `$GLFOS_CC_ROOT/fake-nixos-rebuild.calls`).

## `mkfs.ext4`, `sgdisk`, `systemctl`, `lsblk`, `smbclient`

Même modèle pour les cinq (préfixe `FAKE_MKFS_EXT4`, `FAKE_SGDISK`,
`FAKE_SYSTEMCTL`, `FAKE_LSBLK`, `FAKE_SMBCLIENT`) :

| Variable | Effet |
|---|---|
| `<PRÉFIXE>_OUTPUT` | fichier recopié sur la sortie standard (ex. `tests/corpus/lsblk/*.json`) |
| `<PRÉFIXE>_CODE`, `<PRÉFIXE>_CODES_FILE` | code de sortie (fixe, ou une ligne consommée par appel) |
| `<PRÉFIXE>_LOG` | journal des arguments (défaut `$GLFOS_CC_ROOT/fake-<nom>.calls`) |

Ils n'ouvrent aucun périphérique : un test vérifie les **arguments** reçus
dans le journal, jamais un effet sur un disque.

## Tests

`crates/system/tests/fake_programs.rs` vérifie ces comportements (codes,
contrôle du dossier préparé, verrou, restauration, reprise après plantage).
