# Intégration dans glf-os (jalon J5)

Liste précise de ce qu'il faudra changer dans le dépôt **glf-os** pour que le
Centre de contrôle remplace les cinq anciennes applications. **Rien de tout cela
n'est fait** : ce document ne modifie pas glf-os, ne pousse rien, et c'est à
l'utilisateur de décider quoi appliquer et quand (spec §9, §10 J5).

Limite : le dépôt glf-os n'est pas dans l'environnement de travail. Les noms de
paquets, de politiques polkit et de lanceurs ci-dessous sont ceux **relevés sur
un système GLF OS installé** (`/run/current-system/sw/...`) et dans les dépôts des
anciennes applications ; les **chemins des fichiers de glf-os** (modules,
liste de paquets) sont marqués « à vérifier » quand ils ne sont pas certains.
Seul `modules/glf-apps/glf-scx` est cité par le README de glf-scx.

## 1. Le paquet

Ce dépôt expose `packages.<système>.glfos-control-center` (aussi `default`) par
son `flake.nix`, construit par `package.nix` (`rustPlatform.buildRustPackage`,
sans Meson). Il contient :

| Chemin | Contenu |
|---|---|
| `bin/glfos-control-center` | l'application (seule enveloppée par `wrapGAppsHook4`) |
| `libexec/glfos-control-center-helper` | le helper root, **non enveloppé** (pkexec exécute exactement le chemin de la policy) |
| `share/applications/` | `org.glfos.ControlCenter.desktop` et un `org.glfos.ControlCenter.<panneau>.desktop` par panneau |
| `share/polkit-1/actions/org.glfos.control-center.policy` | l'action unique `org.glfos.control-center.apply` (`auth_admin_keep`), `exec.path` = le helper |
| `share/metainfo/`, `share/icons/`, `share/locale/` | metainfo, icônes, traductions (`fr`, `de`, `es`, `it`, `pt`, `br`, `nl`, `wa`) |

### Comment glf-os l'appelle

`nix` et `nixos-rebuild` sont des **arguments** du paquet : le helper les appelle
par leur chemin du store, fixé à la compilation (jamais par `PATH`). Pour qu'ils
soient ceux du système (même version que celle qui reconstruit), glf-os doit
appeler le paquet ainsi (ANS-REQ-IMPL-02-001) :

```nix
glfos-control-center = pkgs.callPackage <chemin>/package.nix {
  nix = config.nix.package;
  nixos-rebuild = config.system.build.nixos-rebuild;
};
```

Avec le flake du dépôt directement (`inputs.glfos-control-center.packages.${system}.default`),
le `nix` de nixpkgs est utilisé : acceptable, mais pas aligné sur le système.
Autres programmes figés à la compilation (`passthru.helperPrograms`) : `nix-instantiate`,
`nixfmt`, `lsblk`, `blkid`, `sgdisk`, `mkfs.ext4`, `smbpasswd`, `mkpasswd`,
`loginctl`, `pkill`, `pgrep`, `umount`, `stat`, `rm`.

## 2. Paquets à remplacer et à retirer

Dans la liste des paquets du système de glf-os (à vérifier : probablement
`environment.systemPackages` d'un module `glf-apps/…`, avec le dépôt de chacune
des applications en entrée de flake ou en paquet local) :

| À retirer | pname / binaire (relevés sur un système installé) | Remplacé par |
|---|---|---|
| GLF Customizer | `glf-customizer` (`bin/glf-customizer`), `org.glfos.customizer.desktop` | panneaux Personnalisation, Utilisateurs, À propos |
| Nix Firewall Manager | `nix-firewall-mngt`, `org.glfos.nixfirewall.desktop` | panneau Pare-feu |
| Nix-disk | `nix-disk`, `nix-disk.desktop` | panneau Disques |
| GLF Nix Samba | `glfos-nix-samba` (1.4.0), `glfos-nix-samba.desktop` | panneau Partages réseau |
| GLF-scx | `glf-scx` (`bin/glf-scx`, `libexec/glf-scx-boot`), `org.glfos.scx.desktop` | panneau Processeur |

À ajouter : `glfos-control-center` (section 1). Les cinq dépôts d'origine ne sont
plus des entrées de flake de glf-os une fois la bascule faite.

Ne pas oublier les références indirectes aux anciens binaires : épinglage dans
un lanceur de tableau de bord (GNOME `favorite-apps`, Plasma), documentation,
scripts de glf-os qui lanceraient `glf-customizer` ou `nix-firewall-mngt` (à
rechercher par `grep` dans glf-os : noms ci-dessus).

## 3. Policies polkit

État actuel, relevé sur un système installé :

| Action | Origine | Cible |
|---|---|---|
| `org.glfos.customizer.apply` (`org.glfos.customizer.policy`) | glf-customizer | `exec.path` = `glf-customizer` (`pkexec glf-customizer --apply`) |
| `org.glfos.nixfirewall` | nix-firewall-mngt | `exec.path` = `nix-firewall-mngt` |
| `org.glfos.nixdiskmanager` | nix-disk | `nix-disk` |
| `org.glfos.scx.boot` | glf-scx | `exec.path` = `libexec/glf-scx-boot` |
| (glfos-nix-samba : `pkexec bash <script>` généré dans `/tmp`) | — | aucune action propre |

Elles disparaissent avec le retrait des paquets (les fichiers `.policy` sont dans
chaque paquet). Elles sont remplacées par **une seule** action,
`org.glfos.control-center.apply`, installée par le paquet du Centre de contrôle.

**Policy de `glf-scx-boot` à remplacer** : `org.glfos.scx.boot` (« Choose the CPU
scheduler started at boot », `auth_admin_keep`) vise un exécutable qui n'existe
plus. Son rôle (écrire `/var/lib/glf-scx/config.toml` avec une liste fermée
d'ordonnanceurs et de modes) est absorbé par le helper commun
(`SchedulerHandler`, mêmes validations) sous l'action
`org.glfos.control-center.apply`. Vérifier dans glf-os qu'**aucune règle**
(`security.polkit.extraConfig`, fichier `.rules`) ne référence
`org.glfos.scx.boot` ou `org.glfos.customizer.apply` ; en retirer les références.

À ne **pas** retirer : les règles polkit du **service** `scx_loader` (D-Bus
`org.scx.Loader`, module `glf-scx` de glf-os). Le panneau Processeur parle
directement à ce service, qui gère lui-même son autorisation.

Prérequis polkit/pkexec du système :

- **`security.polkit.enable = true`** et le wrapper setuid de pkexec :
  **`security.polkit.enablePkexecWrapper = true`** (sinon `/run/wrappers/bin/pkexec`
  n'existe pas : le panneau signale « pkexec non setuid » au lancement et passe en
  lecture seule). À activer dans le module de glf-os qui installe le Centre de contrôle.
- Un agent polkit dans la session (GNOME et Plasma en fournissent un).

## 4. Alias et lanceurs des anciennes applications

Pendant la version de transition, fournir les anciens noms comme alias qui
ouvrent le panneau correspondant (spec §3.4). Le paquet du Centre de contrôle
**ne les installe pas** (aucun alias dans `package.nix`) : à définir côté glf-os,
par exemple avec `writeShellScriptBin` :

| Ancien binaire | Alias vers |
|---|---|
| `nix-firewall-mngt` | `glfos-control-center --panel firewall` |
| `nix-disk` | `glfos-control-center --panel disks` |
| `glf-customizer` | `glfos-control-center --panel customization` |
| `glfos-nix-samba` | `glfos-control-center --panel network-shares` |
| `glf-scx` | `glfos-control-center --panel scheduler` |

Un alias doit transmettre l'échec s'il y en a un (`exec`), et ne jamais
appeler `glf-customizer --apply` : cette option n'existe plus, l'application passe
par le helper.

`.desktop` : les anciens fichiers (`org.glfos.customizer.desktop`,
`org.glfos.nixfirewall.desktop`, `nix-disk.desktop`, `glfos-nix-samba.desktop`,
`org.glfos.scx.desktop`) disparaissent avec leurs paquets. Les remplaçants,
fournis par le Centre de contrôle, sont `org.glfos.ControlCenter.desktop` et
un fichier par panneau :

| Panneau | Fichier | `Exec` |
|---|---|---|
| Personnalisation | `org.glfos.ControlCenter.customization.desktop` | `glfos-control-center --panel customization` |
| Utilisateurs | `org.glfos.ControlCenter.users.desktop` | `--panel users` |
| À propos | `org.glfos.ControlCenter.about.desktop` | `--panel about` |
| Pare-feu | `org.glfos.ControlCenter.firewall.desktop` | `--panel firewall` |
| Partages réseau | `org.glfos.ControlCenter.network-shares.desktop` | `--panel network-shares` |
| Disques | `org.glfos.ControlCenter.disks.desktop` | `--panel disks` |
| Processeur | `org.glfos.ControlCenter.scheduler.desktop` | `--panel scheduler` |

(le panneau `demo` a aussi son `.desktop` : la feature `demo` est dans les features par défaut du registre ; voir la section 8, étape 5.)
Si glf-os fournit un menu ou un dossier d'applications (`glf-gaming.menu` est
présent sur un système installé), y référencer les nouveaux identifiants.

## 5. Module de glf-scx

Module : `modules/glf-apps/glf-scx` (d'après le README de glf-scx ; à vérifier).
Il installe `scx_loader` et ses règles polkit : **il reste**. À modifier :

1. **Retirer le paquet `glf-scx`** de ce que le module installe (section 2), et
   toute référence à `glf-scx-boot`.
2. Ajouter le paquet `glfos-control-center` (ou le laisser au module général de
   la section 1 ; le panneau Processeur est masqué si `scx_loader` est absent, avec
   un message « Le service scx_loader n'est pas disponible »).
3. **Fichier de démarrage** : le panneau lit et écrit toujours
   `/var/lib/glf-scx/config.toml`, au même chemin et au même format que glf-scx ;
   le module qui le fait lire par `scx_loader` (via `/etc/scx_loader/config.toml`)
   ne change pas. Question de la spec §11.5 (le renommer avec une migration côté
   glf-os ?) : **gardé tel quel** tant que l'utilisateur ne décide pas autrement.
4. `scx_loader` doit garder sa règle polkit pour les utilisateurs de la session
   active : sans elle, le panneau affiche le message « polkit refuse ».

## 6. Ce que glf-os doit continuer à fournir

Le Centre de contrôle s'appuie sur des éléments de glf-os qui **ne changent pas** :

- `glf-update` (≥ 1.5.0) : le helper appelle `glf-update --apply-config --staged <dossier> [--switch]`,
  sinon le repli `nixos-rebuild`. Aucune modification de glf-update n'est requise.
  `glfos-update.service`/`.timer` et le verrou `/run/lock/glf-update.lock` sont
  lus pour détecter une mise à jour en cours (tout renommage côté glf-os casserait
  cette détection : le signaler au projet).
- `/etc/glf/customizer/catalog.json` et `advanced.json` (catalogues publiés par
  glf-os ; les panneaux Personnalisation, Utilisateurs et À propos en dépendent).
- Le branchement de `customized.nix` et `glf-customizer-state.nix` dans `flake.nix`,
  et leur format (inchangé).
- `flake.nix` avec l'en-tête `# GLF-FLAKE-SCHEMA: <n>` et `inputs`/`pkgs-unstable`
  en `specialArgs` (les modules générés de `GLF-Apps/` les utilisent).
- `configuration.nix` qui importe `./customConfig` ; `customConfig/default.nix`
  recevra **une ligne** d'import `./GLF-Apps` ajoutée par le Centre de contrôle.
  L'installeur de GLF OS ne doit rien changer à ce fichier.
- Le domaine gettext `glf-advanced` (libellés du mode avancé), chargé à part ;
  le Centre de contrôle utilise son propre domaine `glfos-control-center`.
- `nixos-rebuild`, `nix`, `systemd`, `polkit`, `samba` (côté serveur, pour les
  partages locaux), `cifs-utils` et son wrapper (pour les montages distants :
  le panneau signale ces prérequis s'ils manquent), `smbclient` (découverte du
  réseau, `GLFOS_CC_SMBCLIENT` ou celui du système).

## 7. Données des utilisateurs : rien à migrer côté glf-os

La migration des fichiers des anciennes applications est faite **par le Centre de
contrôle**, au premier lancement, avec résumé et accord de l'utilisateur
(`customConfig/firewall.nix`, `samba*.nix`, montages de `hardware-configuration.nix`).
glf-os n'a rien à livrer pour cela. À savoir pour le support :

- les anciens fichiers sont remplacés par `customConfig/GLF-Apps/<panneau>/` ;
- les fichiers de glf-customizer et `/var/lib/glf-scx/config.toml` sont inchangés ;
- un retour arrière vers une génération antérieure à l'installation du Centre de
  contrôle restaure les anciennes applications, mais les anciens fichiers
  migrés n'y sont plus : prévoir un message dans les notes de version.

## 8. Ordre de bascule proposé

1. Publier le Centre de contrôle (tag de version) et l'ajouter à glf-os **avec**
   les cinq anciennes applications (coexistence : les anciennes applications
   continuent de fonctionner sur des fichiers non migrés) ; activer
   `security.polkit.enablePkexecWrapper`.
2. Fournir les alias de la section 4 sous des noms **différents** si les
   anciens paquets sont encore installés (conflit de `bin/`) ; sinon, passer
   à l'étape 3 dans la même version.
3. Version de transition : retirer les cinq paquets, activer les alias,
   adapter le module `glf-scx`, retirer les références polkit.
4. Version suivante : retirer les alias.
5. **Avant toute livraison** : retirer la feature `demo` des features par défaut de
   `crates/registry` et `crates/registry/views` (elle y est aujourd'hui, avec un
   commentaire « à retirer dès que les vrais panneaux sont inscrits ») : sinon le
   paquet livre le panneau Démo, son `.desktop` et son écriture de `/etc/glfos-demo.txt`.
   Ce changement est dans ce dépôt, pas dans glf-os (demande à INTEG-00).

## 9. À vérifier avant la bascule

Sur une machine virtuelle ou un système GLF OS réel (rien de ceci n'a pu être
fait ici, COMMON §4) :

- `nix build` du paquet dans glf-os avec `nix`/`nixos-rebuild` du système ;
- `pkexec` : une application réelle, avec la fenêtre polkit de l'action
  `org.glfos.control-center.apply` ;
- migration réelle de `firewall.nix`, des fichiers Samba et des montages ;
- panneau Processeur avec `scx_loader` actif (relevé, bascule, choix de démarrage) ;
- reconstruction pendant une mise à jour automatique de glf-update ;
- retour arrière : démarrage sur une génération antérieure ;
- tests système de ce dépôt : `nix build .#checks.x86_64-linux.package-contents`,
  puis la CI de nuit (`legacyPackages.x86_64-linux.nightly.vm-*`).

## 10. Questions ouvertes qui touchent l'intégration (décisions de l'utilisateur)

- **TODO Q4** (spec §4.6) : l'index `customConfig/GLF-Apps/default.nix` généré par
  le helper ne liste que les modules qui **existent** après le plan ; la spec dit
  « tous les panneaux compilés, éventuellement vides ». Comportement actuel gardé
  en attendant : rien à changer dans glf-os, mais la spec et le code divergent.
- **TODO Q5** (spec §8.7) : la MSRV 1.92 n'est pas vérifiée en CI (la chaîne Rust
  vient de nixpkgs, 1.99) ; ajouter `rust-overlay` au flake pour un job MSRV, ou
  seulement déclarer `rust-version`. Sans effet sur glf-os tant que le paquet est
  construit avec le Rust de nixpkgs.
- **TODO Q7** : un mot de passe Samba en clair est stocké dans
  `/var/lib/nix-samba/pending-passwords/<compte>` (0600 dans 0700) quand le
  compte n'existe pas encore (BUG-TEST-12-003). Option recommandée par l'équipe :
  refuser tant que le compte n'existe pas. À trancher **avant** de livrer le
  panneau Partages réseau à tous les utilisateurs.
- Spec §11.5 : renommer ou non `/var/lib/glf-scx/config.toml` (section 5).
