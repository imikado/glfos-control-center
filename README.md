# GLF OS Control Center

Tous les réglages de GLF OS dans une seule application : pare-feu, disques, partages
réseau, processeur (ordonnanceur scx), utilisateurs, personnalisation. Elle remplace
glf-customizer, glf-scx, nix-disk, nix-firewall-mngt et glfos-nix-samba.

> **Version de test.** Merci de l'essayer sur votre GLF OS et de signaler tout problème.

## Tester sur votre GLF OS

Prérequis : GLF OS 26.11 ou plus récent, connexion Internet, environ 30 minutes (le
paquet est compilé sur votre machine lors de la première installation).

### 1. Faire une sauvegarde

```sh
sudo cp -a /etc/nixos ~/nixos-sauvegarde
```

### 2. Ajouter le Centre de contrôle à la configuration

Ouvrez `/etc/nixos/flake.nix` en administrateur (`sudo nano /etc/nixos/flake.nix`).

Dans le bloc `inputs = { … };`, ajoutez la ligne :

```nix
    glfos-cc.url = "github:imikado/glfos-control-center";
```

Dans `modules = [ … ];`, ajoutez la ligne suivante après `./customized.nix` :

```nix
          { environment.systemPackages = [ inputs.glfos-cc.packages.${system}.default ]; }
```

Le résultat ressemble à ceci :

```nix
  inputs = {
    glf-channels.url = "…";
    …
    glfos-cc.url = "github:imikado/glfos-control-center";
  };
  …
        modules = [
          glf.nixosModules.default
          ./configuration.nix
          ./customized.nix
          { environment.systemPackages = [ inputs.glfos-cc.packages.${system}.default ]; }
          { nixpkgs.config = nixpkgsConfig; }
        ];
```

### 3. Installer

```sh
cd /etc/nixos
sudo nixos-rebuild switch --flake .#GLF-OS
```

La première fois, la compilation prend 20 à 30 minutes. L'icône **Centre de contrôle
GLF OS** apparaît ensuite dans les applications (une seule icône ; tapez aussi
« pare-feu » ou « disques » dans la recherche).

Le Centre de contrôle fait désormais partie de votre système : il reste après un
redémarrage et après un « Appliquer ». Les anciennes applications restent installées
pendant le test.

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

### 5. Signaler un problème

Ouvrez un ticket sur <https://github.com/imikado/glfos-control-center/issues> en
joignant :

- la version : `glfos-control-center --version` ;
- ce que vous avez fait et ce qui s'est passé (une capture d'écran aide) ;
- le résultat du dernier « Appliquer » : `cat /var/lib/glfos-control-center/last-apply.json` ;
- les journaux : `journalctl -b -t glfos-control-center -t pkexec`.

### Mettre à jour vers la dernière version

```sh
cd /etc/nixos
sudo nix flake update glfos-cc
sudo nixos-rebuild switch --flake .#GLF-OS
```

### Désinstaller

Retirez les deux lignes ajoutées à l'étape 2, puis :

```sh
cd /etc/nixos
sudo nixos-rebuild switch --flake .#GLF-OS
```

Les réglages déjà appliqués restent en place (fichiers dans
`/etc/nixos/customConfig/GLF-Apps/`). Pour revenir exactement à l'état d'avant le
test : `sudo cp -a ~/nixos-sauvegarde/. /etc/nixos/` puis la même commande.

## Développement

Voir `docs/` (spécification, ajout d'un panneau, intégration dans glf-os).

```sh
nix develop          # environnement de développement
nix build            # paquet
nix run              # interface seule, sans « Appliquer »
```
