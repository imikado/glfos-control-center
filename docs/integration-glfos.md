# Intégration dans glf-os (jalon J5)

Liste précise de ce qu'il faudra changer dans le dépôt **glf-os** pour que le
Centre de contrôle remplace les cinq anciennes applications. **Rien de tout cela
n'est fait** : ce document ne modifie pas glf-os, ne pousse rien, et c'est à
l'utilisateur de décider quoi appliquer et quand (spec §9, §10 J5).

**Vérifié** contre le dépôt réel de glf-os (commit `3ffe975`, branche `testing`,
lecture seule). Les chemins cités sont relatifs à ce dépôt. Légende : **[vérifié]**
= constaté dans le dépôt ; **[à vérifier]** = le dépôt ne permet pas de trancher
(sources des anciennes applications absentes, besoin d'un système installé ou
d'une VM).

## 1. Comment glf-os importe et appelle les paquets  [vérifié]

Structure réelle :

- `flake.nix` (racine) : inputs `glf-channels`, `nixpkgs`, `nixpkgs-unstable` et
  **`glf-apps` = `path:./modules/glf-apps`**, un sous-flake. Il expose
  `nixosModules.default` (= `./modules` + `glf-apps.nixosModules.glf-openrgb`, avec
  `nixpkgs.overlays = [ glfOverlay ]`) et `overlays.default`.
- `modules/glf-apps/flake.nix` : un input **`flake = false`** par application
  (`nix-disk`, `nix-firewall-mngt`, `glf-customizer`, `glf-scx` (épinglé à une
  révision), `glfos-nix-samba`, etc.) et un **overlay** qui les construit :
  `nix-disk = retagGlfApp (final.callPackage "${nix-disk}/package.nix" { })`,
  `glf-customizer` (`…/package.nix`), `glf-scx` (`…/package.nix`),
  `glfos-nix-samba` (`…/default.nix`), `nix-firewall-mngt`
  (`final.callPackage nix-firewall-mngt { }`). `retagGlfApp` remplace la ligne
  `Categories=` des `.desktop` par `X-GLF-Apps;` (section 4). Les paquets sont
  aussi listés dans `packages.<système>` du sous-flake.
- `modules/glf-apps/default.nix` importe `./glf-customizer`, `./glf-update`,
  `./glf-app-menu.nix`, `./glfos-nix-samba.nix`, `./glfos-welcome-screen.nix`,
  `./nix-disk.nix`, `./nix-firewall-mngt.nix`, `./pkexec.nix`. Chaque module
  d'application est une ligne `environment.systemPackages = [ pkgs.<nom> ]`.
- Le système installé (`userconfig/flake.nix`, en-tête `# GLF-FLAKE-SCHEMA: 2`)
  prend `glf.nixosModules.default`, `./configuration.nix`, `./customized.nix`, et
  passe `inputs` et `pkgs-unstable` en `specialArgs`.

### Le paquet du Centre de contrôle

Ce dépôt expose `packages.<système>.glfos-control-center` (aussi `default`) par
son `flake.nix`, construit par `package.nix` (`rustPlatform.buildRustPackage`,
sans Meson). Il contient :

| Chemin | Contenu |
|---|---|
| `bin/glfos-control-center` | l'application (seule enveloppée par `wrapGAppsHook4`) |
| `libexec/glfos-control-center-helper` | le helper root, **non enveloppé** (pkexec exécute exactement le chemin de la policy) |
| `share/applications/` | `org.glfos.ControlCenter.desktop` et un `org.glfos.ControlCenter.<panneau>.desktop` par panneau (sans le panneau Démo, retiré des features par défaut : BUG-IMPL-20-003) |
| `share/polkit-1/actions/org.glfos.control-center.policy` | l'action unique `org.glfos.control-center.apply` (`auth_admin_keep`), `exec.path` = le helper |
| `share/metainfo/`, `share/icons/`, `share/locale/` | metainfo, icônes, traductions (`fr`, `de`, `es`, `it`, `pt`, `br`, `nl`, `wa`) |

### Comment l'ajouter à glf-os

Suivre le mécanisme existant : dans `modules/glf-apps/flake.nix`, un input
`glfos-control-center` (`flake = false`) et une ligne d'overlay ; puis un module
`modules/glf-apps/glfos-control-center.nix` importé par `modules/glf-apps/default.nix`.

`nix` et `nixos-rebuild` sont des **arguments** de `package.nix` : le helper les
appelle par leur chemin du store, fixé à la compilation (jamais par `PATH`).
Constat : `modules/glf-apps/glf-update/default.nix` (l.55-70) utilise `pkgs.nix` et
`pkgs.nixos-rebuild` ; **aucun module de glf-os n'utilise `config.nix.package` ni
`config.system.build.nixos-rebuild`**. Constaté sur un système GLF OS installé
(26.11.20261208, 2026-12-19) : `nixos-rebuild` y est `nixos-rebuild-ng-26.11` et `nix`
est `nix-2.35.6`, tous deux venus de `pkgs`.

**Décision de l'utilisateur (2026-12-19) : dans l'overlay**, comme les autres
GLF Apps, enveloppé dans `retagGlfApp` (section 4) :

```nix
glfos-control-center = retagGlfApp (final.callPackage "${glfos-control-center}/package.nix" { });
```

`nix` et `nixos-rebuild` sont alors ceux de nixpkgs (`final.nix`,
`final.nixos-rebuild`), les mêmes que ceux de `glf-update` ; glf-os ne change pas
`nix.package`, donc `final.nix` est aussi le `nix` du système. Si glf-os change un
jour `nix.package` (Lix…), passer l'appel dans un module avec
`nix = config.nix.package; inherit (pkgs) nixos-rebuild;` (ANS-REQ-IMPL-02-001).

Autres programmes figés à la compilation (`passthru.helperPrograms`) :
`nix-instantiate`, `nixfmt`, `lsblk`, `blkid`, `sgdisk`, `mkfs.ext4`, `smbpasswd`,
`mkpasswd`, `loginctl`, `pkill`, `pgrep`, `umount`, `stat`, `rm` : rien à fournir
côté glf-os.

## 2. Paquets à remplacer et à retirer  [vérifié]

| À retirer | Où dans glf-os |
|---|---|
| `glf-customizer` | `modules/glf-apps/glf-customizer/default.nix` : `environment.systemPackages = [ pkgs.glf-customizer ]`, sous `glf.packages.glf-customizer.enable` (défaut : `config.glf.environment.enable`). **Le dossier reste** (catalogue, options, migrations : section 6) : seule la ligne du paquet et l'option associée partent. |
| `nix-firewall-mngt` | `modules/glf-apps/nix-firewall-mngt.nix` (fichier entier, et son import dans `modules/glf-apps/default.nix`) |
| `nix-disk` | `modules/glf-apps/nix-disk.nix` (fichier entier, et son import) |
| `glfos-nix-samba` | `modules/glf-apps/glfos-nix-samba.nix` (fichier entier, et son import) |
| `glf-scx` | `modules/gaming/scx.nix` : `pkgs.glf-scx` dans `environment.systemPackages` (section 5) |

Pour les cinq : retirer aussi l'input, la ligne d'overlay, l'entrée de `packages` et
le paramètre de `outputs` dans `modules/glf-apps/flake.nix` (input de `nix-disk` sur
la branche `feat/shared-disk`, `glf-scx` sur une révision épinglée), puis régénérer
le `flake.lock` du sous-flake (par l'équipe).

Noms des binaires et des `.desktop` des paquets retirés, **[vérifié sur un système
installé]** (GLF OS 26.11.20261208, 2026-12-19) : binaires `glf-customizer` (0.3.1),
`nix-firewall-mngt` (1.0.9), `nix-disk` (2.4.7), `glfos-nix-samba` ;
`org.glfos.customizer.desktop`, `org.glfos.nixfirewall.desktop`, `nix-disk.desktop`,
`glfos-nix-samba.desktop`, tous avec `Categories=X-GLF-Apps;` (retagGlfApp).
`glf-scx` et `org.glfos.scx.desktop` : **[à vérifier]**, absents de ce système où
la fonction `glf.features.gaming.apps.scx.enable` est désactivée.

À ajouter : `glfos-control-center` (section 1).

### Références indirectes (recherche par grep dans glf-os)  [vérifié]

- `README.md` (l.115-117) et les `README-*.md` : le tableau des applications cite
  `nix-disk`, `nix-firewall-mngt`, `glfos-nix-samba` : à mettre à jour.
- `modules/gaming/scx.nix` : règle polkit `org.glfos.scx.boot` (section 3).
- `modules/glf-apps/glf-update/` ne référence **aucune** des cinq applications
  (seulement `customized.nix`, `glf-customizer-state.nix` et `/run/glf-customizer`).
- `ci/cache-all.nix`, `ci/tests/openrgb.nix`, `.gitlab-ci.yml`, `Justfile` ne
  référencent que les fichiers du catalogue (`modules/glf-apps/glf-customizer/…`),
  pas les paquets retirés. `ci/changelog-prompt.md` et `ci/mcp-framagit.py`
  citent le dépôt `glf-customizer` comme composant du journal des modifications.
- Aucun favori GNOME (`modules/desktop-environments/gnome-integration.nix`, l.518),
  ni `modules/glf-apps/glf-app-menu.nix`, ni `modules/aliases.nix` ne désigne un
  des anciens lanceurs ou binaires.

## 3. Policies polkit  [vérifié, sauf glf-scx]

Les fichiers `.policy` sont dans les paquets des anciennes applications. Actions
relevées dans `/run/current-system/sw/share/polkit-1/actions/` d'un système installé
(2026-12-19), toutes en `auth_admin_keep` ; `org.glfos.scx.boot` reste **[à vérifier]**
(glf-scx absent de ce système) :

| Action | Origine | Cible |
|---|---|---|
| `org.glfos.customizer.apply` | glf-customizer | `pkexec glf-customizer --apply` |
| `org.glfos.nixfirewall` | nix-firewall-mngt | `nix-firewall-mngt` |
| `org.glfos.nixdiskmanager.manage` (`org.glfos.nixdiskmanager.policy`) | nix-disk | `nix-disk` |
| `org.glfos.scx.boot` | glf-scx | `libexec/glf-scx-boot` |
| (glfos-nix-samba : `pkexec bash <script>` généré dans `/tmp`) | — | aucune action propre |

Elles disparaissent avec les paquets et sont remplacées par **une seule** action,
`org.glfos.control-center.apply`, installée par le paquet du Centre de contrôle.

Règles polkit dans glf-os (grep `polkit` dans `modules/`) :

- **`modules/gaming/scx.nix`** (`security.polkit.extraConfig`) : règle qui répond
  `YES` à `org.scx.loader.manage-schedulers` **et à `org.glfos.scx.boot`** pour un
  sujet local, actif, du groupe `wheel`. **À modifier** : retirer
  `org.glfos.scx.boot` (l'action n'existera plus) ; **garder**
  `org.scx.loader.manage-schedulers` (le panneau Processeur parle à `scx_loader`
  par D-Bus). Hors du groupe `wheel`, le panneau affiche « polkit refuse ».
- `modules/gaming/peripherals.nix` (l.39-47) : règle sans rapport, à laisser.
- Aucune règle ne référence `org.glfos.customizer.apply`, `org.glfos.nixfirewall`
  ni `org.glfos.nixdiskmanager.manage` (vérifié : `/etc/polkit-1/rules.d/` d'un système installé ne contient aucune règle `glfos`).

Prérequis pkexec : **déjà fournis** par `modules/glf-apps/pkexec.nix`
(`security.polkit.enablePkexecWrapper = lib.mkDefault true`, gardé par
`options.security.polkit ? enablePkexecWrapper`, importé par
`modules/glf-apps/default.nix`, commentaire « Customizer, nix-disk et glf-packages en
dépendent »). Ce module **doit rester** après le retrait des anciens paquets
(ajouter le Centre de contrôle à son commentaire). Un agent polkit est fourni par
GNOME et Plasma.

## 4. Alias et lanceurs des anciennes applications

Constat [vérifié] : glf-os ne définit **aucun alias** vers les anciens binaires
(`modules/aliases.nix`) ; les lanceurs viennent des paquets. Pendant la version de
transition, fournir les anciens noms comme alias qui ouvrent le panneau
correspondant (spec §3.4). Le paquet du Centre de contrôle **ne les installe
pas** : à définir côté glf-os, par exemple avec `writeShellScriptBin` dans le
nouveau module :

| Ancien binaire | Alias vers |
|---|---|
| `nix-firewall-mngt` | `glfos-control-center --panel firewall` |
| `nix-disk` | `glfos-control-center --panel disks` |
| `glf-customizer` | `glfos-control-center --panel customization` |
| `glfos-nix-samba` | `glfos-control-center --panel network-shares` |
| `glf-scx` | `glfos-control-center --panel scheduler` |

Un alias doit transmettre l'échec s'il y en a un (`exec`), et ne jamais appeler
`glf-customizer --apply` : cette option n'existe plus, l'application passe par le
helper.

`.desktop` : les anciens fichiers disparaissent avec leurs paquets. Les
remplaçants, fournis par le Centre de contrôle, sont `org.glfos.ControlCenter.desktop`
et un fichier par panneau :

| Panneau | Fichier | `Exec` |
|---|---|---|
| Personnalisation | `org.glfos.ControlCenter.customization.desktop` | `glfos-control-center --panel customization` |
| Utilisateurs | `org.glfos.ControlCenter.users.desktop` | `--panel users` |
| À propos | `org.glfos.ControlCenter.about.desktop` | `--panel about` |
| Pare-feu | `org.glfos.ControlCenter.firewall.desktop` | `--panel firewall` |
| Partages réseau | `org.glfos.ControlCenter.network-shares.desktop` | `--panel network-shares` |
| Disques | `org.glfos.ControlCenter.disks.desktop` | `--panel disks` |
| Processeur | `org.glfos.ControlCenter.scheduler.desktop` | `--panel scheduler` |

**Menus [vérifié]** : `modules/glf-apps/glf-app-menu.nix` range dans le dossier
« GLF Apps » (XDG `glf-apps.menu`, dconf GNOME `folders/GLF-Apps`) les applications
de catégorie `X-GLF-Apps`, que `retagGlfApp` impose aux anciennes applications. Le
`.desktop` du Centre de contrôle a `Categories=Settings;`
(`data/org.glfos.ControlCenter.desktop.in`) : il ne sera **pas** dans « GLF Apps ».
**Décision de l'utilisateur (2026-12-19)** : glf-os l'enveloppe dans `retagGlfApp`
(section 1) ; les `.desktop` de ce dépôt gardent `Categories=Settings;`, standard
hors glf-os (BUG-IMPL-20-004 clos sans changement de code). Le dossier GNOME `GLF-System`
(liste explicite d'identifiants) ne contient aucun des anciens lanceurs.

## 5. Module glf-scx  [vérifié]

Le module n'est **pas** `modules/glf-apps/glf-scx` (supposition du premier jet) :
c'est **`modules/gaming/scx.nix`**, activé par `glf.features.gaming.apps.scx.enable`
(catalogue : « GLF-scx (CPU scheduler for games) », section `performance`,
**`default = false`**). `modules/gaming/scx-loader.nix` fournit un paquet
`scx-loader` de repli quand nixpkgs n'en a pas. Le module :

- installe `pkgs.glf-scx`, `scxLoader` et `pkgs.scx.rustscheds` ; déclare
  `systemd.packages`/`services.dbus.packages = [ scxLoader ]`, le service
  `scx_loader` (`wantedBy multi-user.target`) et une assertion contre
  `services.scx-loader.enable` ;
- `environment.etc."scx_loader/config.toml".source = "/var/lib/glf-scx/config.toml"`
  (lien vers le fichier de démarrage) et `environment.etc."scx_loader.toml"`
  (`default_mode = "Auto"`, scx_loader refusant un fichier vide) ;
- `systemd.tmpfiles.rules = [ "d /var/lib/glf-scx 0755 root root -" ]` ;
- la règle polkit de la section 3.

À modifier :

1. Retirer `pkgs.glf-scx` de `environment.systemPackages` (et l'input, l'overlay,
   `packages` du sous-flake). Le Centre de contrôle est installé par son propre
   module, que scx soit activé ou non ; le panneau Processeur est masqué si
   `scx_loader` est absent (« Le service scx_loader n'est pas disponible »), donc
   **masqué par défaut** tant que `glf.features.gaming.apps.scx.enable` reste `false`.
2. Retirer `org.glfos.scx.boot` de la règle polkit.
3. **Fichier de démarrage** : le panneau lit et écrit toujours
   `/var/lib/glf-scx/config.toml`, même chemin et même format que glf-scx ;
   `/etc/scx_loader/config.toml` pointe dessus (vérifié). Question de la spec §11.5
   (renommer avec migration côté glf-os ?) : **gardé tel quel**, décision de
   l'utilisateur (2026-12-19) ; aucune migration. Qui crée ce fichier au premier démarrage
   (le lien est pendant tant qu'il n'existe pas) : le binaire `glf-scx` n'est pas
   dans glf-os, **[à vérifier]**.

## 6. Ce que glf-os fournit et que le Centre de contrôle utilise  [vérifié]

- **`glf-update` 1.5.0** (`modules/glf-apps/glf-update/default.nix`,
  `glfUpdateVersion`) : `--capabilities` imprime `apply-config=1`
  (`arguments.nix`) ; `--apply-config --staged DIR [--switch]` (`arguments.nix`,
  `apply-config.nix`). Le dossier préparé doit être un enfant direct de
  **`/run/glf-customizer`** (`STAGED_ROOT`), appartenir à root en `0700`, et ne
  contenir que des fichiers réguliers parmi **`customized.nix`,
  `glf-customizer-state.nix`, `flake.nix`** (les deux premiers obligatoires) : c'est
  ce que produit le helper (`crates/helper/src/rebuild.rs`, `staged_files` et
  `stage`). Les fichiers de `customConfig/` ne passent **pas** par le dossier
  préparé : le helper les écrit lui-même sous `/etc/nixos` avant l'appel et les
  restaure lui-même en cas d'échec ; la transaction de glf-update
  (`transaction.nix`) ne sauvegarde que `flake.nix`, `flake.lock`,
  `configuration.nix`, `customized.nix`, `glf-customizer-state.nix`.
- Verrou **`/run/lock/glf-update.lock`**, journal **`/var/log/glfos-update.log`**,
  unités **`glfos-update.service`** / **`glfos-update.timer`**
  (`glf-update/default.nix`, `services.nix`) : correspondent à ce que lit le Centre
  de contrôle. Tout renommage côté glf-os casserait la détection d'une mise à jour
  en cours : le signaler au projet.
- **Catalogues** : `modules/glf-apps/glf-customizer/features.nix` publie
  `/etc/glf/customizer/catalog.json` (`builtins.toJSON` de `catalog.nix` : clés
  `groups`, `profiles`, `profileAppOverrides`, `desktops`) et
  `/etc/glf/customizer/locale` (domaine `glf-catalog`, un
  `<langue>/LC_MESSAGES/glf-catalog.mo` par langue) ; `modules/advanced/default.nix`
  publie `/etc/glf/customizer/advanced.json` (`schema = 1`, `gate`, `entries`) et
  `/etc/glf/customizer/advanced-locale` (domaine `glf-advanced`). Le code du Centre
  de contrôle attend exactement ces chemins : `/etc/glf/customizer`
  (`crates/core/src/entity/paths.rs`), sous-dossier `locale`
  (`panels/customization/core/src/lib.rs`), `advanced-locale`, domaine `glf-advanced`
  et `SCHEMA = 1` (`crates/customized/src/advanced.rs`), domaine `glf-catalog`
  (`crates/customized/src/catalog.rs`).
- **Options NixOS** : `glf.profile`, `glf.features.<groupe>[.apps.<app>].enable`
  (générées par `features.nix`) et `glf.advanced.enable` (porte du mode avancé).
- **Migration des renommages d'applications** : `features.nix` lance à chaque
  activation (`system.activationScripts.glf-customizer-app-renames`)
  `migrate-app-renames.py /etc/nixos`, qui réécrit par expressions régulières
  `customized.nix` (affectations `glf.features.<g>.apps.<a>.enable` et garde
  `lib.hasAttrByPath [ "glf" "features" "<g>" "apps" "<a>" "enable" ] options`) et
  `glf-customizer-state.nix` (clés `"<g>.apps.<a>.enable"`). Le Centre de contrôle
  écrit le même format (`crates/customized/src/writer.rs`, garde `hasAttrByPath`) :
  compatible. À maintenir : ne pas changer la forme de ces fichiers sans mettre à
  jour ce script.
- **`/etc/nixos`** : `userconfig/customized.nix` (région
  `# >>> glf-customizer managed >>>` … `# <<< glf-customizer managed <<<`, en-tête
  `{ lib, ... }:`) ; `glf-update/customizer.nix` crée ce fichier et le branche dans
  `flake.nix` s'il manque. **`glf-customizer-state.nix` n'est pas livré** par
  `userconfig/` : créé par l'ancienne application ou, à défaut, par le Centre de
  contrôle (le helper l'écrit lui-même s'il manque, et choisit alors le repli
  `nixos-rebuild`).
- `userconfig/flake.nix` : `# GLF-FLAKE-SCHEMA: 2`, `inputs` et `pkgs-unstable` en
  `specialArgs`. `userconfig/customConfig/default.nix` est un module
  `{ lib, config, pkgs, pkgs-unstable, ... }:` **sans** `imports` : le Centre de
  contrôle y ajoutera `imports = [ ./GLF-Apps ];`. L'installeur
  (`buildiso/calamares/modules/nixos/main.py`) écrit `configuration.nix` avec
  `imports = [ ./hardware-configuration.nix ./customConfig ]` : rien à changer.
- Domaine gettext `glf-advanced` (libellés du mode avancé), chargé à part ; le Centre
  de contrôle utilise son propre domaine `glfos-control-center`.
- **Dépendances système** : `modules/network-sharing.nix` installe `pkgs.samba`
  (client, `smbclient`, `smbpasswd`) quand `glf.environment.enable` ;
  `modules/network-discovery.nix` lit `services.samba` pour les annonces. Le serveur
  `services.samba` est déclaré par les fichiers que génère le Centre de contrôle.
  **`cifs-utils`** n'est installé par **aucun** module de glf-os (grep) : sans lui,
  les montages distants du panneau Partages réseau signalent un prérequis manquant ;
  **décision de l'utilisateur (2026-12-19)** : le module du Centre de contrôle
  ajoute `pkgs.cifs-utils` à `environment.systemPackages`.
  `nixos-rebuild`, `nix`, `systemd`, `polkit` : présents.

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
   continuent de fonctionner sur des fichiers non migrés). `security.polkit.enablePkexecWrapper` est déjà activé par défaut (`modules/glf-apps/pkexec.nix`, section 3).
2. Fournir les alias de la section 4 sous des noms **différents** si les
   anciens paquets sont encore installés (conflit de `bin/`) ; sinon, passer
   à l'étape 3 dans la même version.
3. Version de transition : retirer les cinq paquets, activer les alias,
   adapter le module `glf-scx`, retirer les références polkit.
4. Version suivante : retirer les alias.
5. Le panneau Démo n'est plus livré (feature `demo` retirée des features par défaut, BUG-IMPL-20-003, corrigé) ; vérifier à la première construction que `checks.package-contents` est vert.

## 9. À vérifier avant la bascule

Sur une machine virtuelle ou un système GLF OS réel (rien de ceci n'a pu être
fait ici, COMMON §4) :

- `nix build` du paquet dans glf-os (overlay avec `retagGlfApp`, section 1) ;
- noms du binaire, du `.desktop` et de l'action polkit de glf-scx (sections 2 et 3 ; les quatre autres sont vérifiés) ;
- qui crée `/var/lib/glf-scx/config.toml` au premier démarrage (section 5) ;
- le Centre de contrôle et ses lanceurs dans le dossier « GLF Apps » des menus GNOME et Plasma, après `retagGlfApp` (section 4) ;
- les fichiers hérités `customConfig/firewall.nix`, `samba*.nix` : `userconfig/` ne livre que `customConfig/default.nix`, ils sont écrits par les anciennes applications (leur forme exacte vient de leurs dépôts ; absents du système installé consulté le 2026-12-19, où ces applications n'ont jamais servi : `/etc/nixos/customConfig/` n'y contient que `default.nix`) ;
- `pkexec` : une application réelle, avec la fenêtre polkit de l'action
  `org.glfos.control-center.apply` ;
- migration réelle de `firewall.nix`, des fichiers Samba et des montages ;
- panneau Processeur avec `scx_loader` actif (relevé, bascule, choix de démarrage) ;
- reconstruction pendant une mise à jour automatique de glf-update ;
- retour arrière : démarrage sur une génération antérieure ;
- tests système de ce dépôt : `nix build .#checks.x86_64-linux.package-contents`,
  puis la CI de nuit (`legacyPackages.x86_64-linux.nightly.vm-*`).

## 10. Questions ouvertes qui touchent l'intégration (décisions de l'utilisateur)

Q4, Q5 et Q7 sont tranchées (spec §4.6 et §8.7, README du panneau Partages réseau).
Tranchées le 2026-12-19 : paquet appelé dans l'overlay avec `retagGlfApp`
(sections 1 et 4), `cifs-utils` installé par le module (section 6), spec §11.5 :
`/var/lib/glf-scx/config.toml` gardé (section 5). Aucune question ouverte ici.
