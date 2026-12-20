# GLF OS Control Center

Tous les réglages de GLF OS dans une seule application : pare-feu, disques, partages
réseau, processeur (ordonnanceur scx), utilisateurs, personnalisation. Elle remplace
glf-customizer, glf-scx, nix-disk, nix-firewall-mngt et glfos-nix-samba.

> **Version de test.** Merci de l'essayer sur votre GLF OS et de signaler tout problème.

## Aperçu

| | |
|---|---|
| ![Pare-feu](docs/screenshots/firewall.png) | ![Disques](docs/screenshots/disks.png) |
| **Pare-feu** : règles, préréglages (SSH, Steam…), interfaces de confiance | **Disques** : disques détectés, montages au démarrage, formatage |
| ![Partages réseau](docs/screenshots/network-shares.png) | ![Processeur](docs/screenshots/scheduler.png) |
| **Partages réseau** : dossiers distants (NAS) et dossiers partagés (Samba) | **Processeur** : ordonnanceur optimisé scx et son mode |
| ![Utilisateurs](docs/screenshots/users.png) | |
| **Utilisateurs** : création, suppression, groupes | |

Captures prises en mode démonstration (données factices). Les changements ne sont
pas appliqués un par un : la barre du bas les regroupe, puis **Appliquer** montre leur
résumé et reconstruit le système en une fois.

## Tester sur votre GLF OS

Le Centre de contrôle se teste avec une version de GLF OS qui l'intègre : la branche
**`testing-control-center`** du dépôt glf-os. Elle part de la branche `testing` et y
ajoute le Centre de contrôle à la place des cinq anciennes applications (leurs noms
de commande, comme `nix-disk`, ouvrent le panneau correspondant).

Prérequis : GLF OS 26.11 ou plus récent, connexion Internet, environ 30 minutes (le
Centre de contrôle est compilé sur votre machine lors de la première installation).

### 1. Faire une sauvegarde

```sh
sudo cp -a /etc/nixos ~/nixos-sauvegarde
```

### 2. Faire pointer votre flake sur la branche de test

Votre système est décrit par `/etc/nixos/flake.nix`. Sa ligne `glf.url` dit quelle
version de GLF OS utiliser. Ouvrez le fichier en administrateur :

```sh
sudo nano /etc/nixos/flake.nix
```

La branche de test part de la branche `testing` de GLF OS : il faut changer **deux
lignes** du bloc `inputs = { … };`, la source des paquets (`glf-channels.url`) et la
version de GLF OS (`glf.url`). Sur un système installé, elles ressemblent à ceci :

```nix
    glf-channels.url = "git+https://framagit.org/gaming-linux-fr/glf-os/channels-glfos/glf-os-channels.git?ref=main";
    …
    glf.url = "git+https://framagit.org/gaming-linux-fr/glf-os/glf-os.git?ref=main";
```

Remplacez-les par :

```nix
    glf-channels.url = "git+https://framagit.org/gaming-linux-fr/glf-os/channels-glfos/testing-channels.git?ref=main";
    …
    glf.url = "git+https://framagit.org/gaming-linux-fr/glf-os/glf-os.git?ref=testing-control-center";
```

Copiez d'abord les deux lignes d'origine quelque part, pour pouvoir revenir en
arrière. Ne changez rien d'autre (les lignes `nixpkgs.follows`,
`nixpkgs-unstable.follows` et `glf.inputs…` restent telles quelles).

### 3. Installer

```sh
glf-update --switch
```

`glf-update` télécharge la branche, reconstruit le système et demande votre mot de
passe ; `--switch` active la nouvelle version tout de suite (sans cette option, elle
s'active au prochain redémarrage). La première fois, la compilation prend 20 à
30 minutes. L'icône **Centre de contrôle
GLF OS** apparaît ensuite dans le dossier « GLF Apps » (une seule icône ; tapez aussi
« pare-feu » ou « disques » dans la recherche). Les anciennes applications
(nix-disk, pare-feu, glf-customizer, glf-scx, partages Samba) disparaissent.

Le Centre de contrôle fait désormais partie de votre système : il reste après un
redémarrage, après un « Appliquer » et après une mise à jour automatique de GLF OS
(glf-update suit la branche indiquée dans `flake.nix`).

### 4. Quoi tester

- Ouvrez chaque panneau. Si vous utilisiez une ancienne application (pare-feu,
  disques, partages Samba, scx), le panneau propose de reprendre sa configuration :
  acceptez, puis cliquez sur **Appliquer** (votre mot de passe est demandé, c'est
  normal).
- Changez un réglage simple, appliquez, vérifiez que le système se comporte comme
  prévu (port ouvert, disque monté, partage visible…).
- Vérifiez que les textes sont dans votre langue et compréhensibles.

Avant chaque « Appliquer », une sauvegarde de `/etc/nixos` est faite dans
`/var/lib/glfos-control-center/backups/`.


### Mettre à jour vers la dernière version de test

```sh
glf-update --switch
```

### Revenir à GLF OS normal

Remettez dans `/etc/nixos/flake.nix` les deux lignes d'origine (`glf-channels.url` et
`glf.url`), puis :

```sh
glf-update --switch
```

Les anciennes applications reviennent. Les réglages faits avec le Centre de contrôle
restent appliqués (fichiers dans `/etc/nixos/customConfig/GLF-Apps/`), mais les
anciennes applications ne les voient pas. Pour revenir exactement à l'état d'avant le
test : `sudo cp -a ~/nixos-sauvegarde/. /etc/nixos/` puis `glf-update --switch`.

## Développement

Voir `docs/` (spécification, ajout d'un panneau, intégration dans glf-os).

```sh
nix develop          # environnement de développement
nix build            # paquet
nix run              # interface seule, sans « Appliquer »
```
