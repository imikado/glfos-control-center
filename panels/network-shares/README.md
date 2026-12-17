# Panneau `network-shares` — Network Shares

Portage de glfos-nix-samba. Toutes les fonctions de l'ancienne application sont
reprises (liste de parité : `docs/TEST_PARITY.md`, annexe B).

| | |
|---|---|
| Rôle | Partages réseau : monter des dossiers distants (cifs), partager des dossiers locaux (Samba), fichiers d'identifiants, parcourir le réseau |
| Groupe | `network` (ordre 600) |
| Fonctionnalités (§4.8) | `remote` (partages distants), `local` (partages Samba), `credentials` (fichiers d'identifiants, immédiat), `discovery` (serveurs et partages du réseau), `bookmarks` (signets et raccourcis), `requirements` (prérequis cifs, avertissements) |
| Fichiers gérés | `customConfig/GLF-Apps/network-shares/{settings.json, samba.nix, samba-server.nix}` |
| Module généré | `fileSystems` (cifs, systemd automount), `environment.systemPackages` (cifs-utils), `services.samba`, `users.users` / `users.groups` des comptes dédiés |
| Reconstruction | `boot` (décision provisoire : un redémarrage applique les montages) |
| Actions root | `set_samba_password` et `remove_samba_account` (après la reconstruction), `write_credentials_file` (immédiate, `/etc/samba/credentials/<nom>` en 0600) |
| Migration « version 0 » | `customConfig/{samba.nix, samba_setup.nix, samba-server.nix}` lus par l'arbre syntaxique ; noms des signets repris des signets GTK ; imports retirés de `default.nix` et anciens fichiers supprimés |
| Mode `--demo` | un partage distant, deux partages locaux, un serveur et ses partages simulés (`files::demo_snapshot`, `discovery::infrastructure`) |

## Données

`settings.json` : sections `remote` et `local`. **Aucun mot de passe** : ils ne
vivent qu'en mémoire (`SecretString`), puis passent au helper par l'entrée standard
(`smbpasswd -s -a`). `smbclient` reçoit le mot de passe par l'environnement
(`PASSWD`), jamais en argument. Les options imposées (`_netdev`, `file_mode=0775`,
`dir_mode=0775`, `nofail`, `x-gvfs-hide`) sont ajoutées à l'écriture et retirées
à la lecture : elles ne se dupliquent pas (bogue de nix-samba). Un fichier qui
utilise `lib` ou `pkgs` est lu normalement, jamais comme vide.

`samba-server.nix` n'existe que s'il y a des partages locaux (sinon supprimé).

## Écarts avec l'ancienne application

- Pas de champ « type de système de fichiers » : seul `cifs` est géré ; un montage
  existant d'un autre type met le panneau en mode dégradé (jamais remis à zéro).
- Pas de déplacement de fichier d'identifiants : le helper n'écrit jamais sous
  `/etc/nixos`. Les identifiants sont créés sous `/etc/samba/credentials/<nom>` ;
  un chemin sous `/etc/nixos` hérité reste toléré tant qu'il n'est pas modifié et
  est signalé dans les avertissements.
- Le mode « au démarrage » ajoute toujours `x-systemd.automount`.
- Mot de passe d'un compte absent de `/etc/passwd` : fichier en attente
  `/var/lib/nix-samba/pending-passwords/<compte>` (0600, texte, root seul), appliqué
  par le service `nix-samba-pending-passwords` ; groupe `nix-samba-share` conservé.
- Exception assumée (décision de l'utilisateur, Q7 option A) : le mot de passe en
  attente est stocké **en clair** dans ce fichier `0600` (root) placé dans un
  dossier `0700`, comme le faisait nix-samba ; il est supprimé dès son application
  au premier démarrage suivant par `nix-samba-pending-passwords`. Il n'apparaît ni
  dans les journaux ni dans le dépôt Nix.
- Dépendance ajoutée : `mdns-sd` (découverte des serveurs), `Cargo.lock` modifié.

## Organisation

- `core/` (`glfos-panel-network-shares`, sans GTK) : `src/<fonctionnalité>/{domain,infrastructure}`,
  `src/files.rs`, `src/nix/`, `src/migration.rs`, `src/privileged.rs` (helper), `src/shared/`.
- `ui/` (`glfos-panel-network-shares-ui`) : accueil (`src/lib.rs`) et une page par fonctionnalité.
- `data/` : fragment `.desktop`.

Vérifier l'architecture : `cargo xtask check-architecture`.
