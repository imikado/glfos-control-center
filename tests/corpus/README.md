# Corpus de tests : fichiers réels anonymisés et variantes

Ce dossier rassemble les fichiers sur lesquels sont testés la lecture, la
migration et l'insertion d'imports du Control Center (spec §8.2, « Corpus
réel »), et sur lesquels le harnais `tools/legacy-harness/` fige le
comportement des anciennes applications (tests de caractérisation).

Propriétaire : TEST-00. Les autres agents le **lisent** ; pour y ajouter un
fichier, faire une demande à TEST-00 (`requests/REQ-<ID>-…`).

## Règles

- **Anonymisation obligatoire avant tout commit** : empreintes de mots de
  passe, noms d'hôte, noms d'utilisateur, UUID/PARTUUID, numéros de série,
  adresses IP et MAC, noms de partages réels. Valeurs factices utilisées :

  | Donnée | Valeur factice |
  |---|---|
  | `hashedPassword`, `initialHashedPassword` | `$ANONYMIZED$NOT-A-REAL-HASH` |
  | Nom d'hôte | `glf-host`, `glf-desktop`, `glf-laptop` |
  | Utilisateurs | `glfuser`, `alice`, `bob`, `eve`, `carole` |
  | UUID ext4/btrfs/LUKS | `00000000-0000-4000-8000-0000000000xx`, `22222222-…` (premier groupe = un chiffre répété) |
  | PARTUUID | `11111111-1111-4111-8111-1111111111xx` |
  | Identifiant FAT | `AAAA-0001`, `BBBB-…`, `CCCC-…` (premier groupe répété) |
  | Identifiant NTFS | `0000000000000xxx` |
  | Numéro de série | `SERIAL-ANON-n` |
  | Serveurs | `nas.example`, `192.0.2.10` (plage de documentation) |

- `check-anonymized.sh` vérifie tout le dossier (y compris `expected/`) et
  échoue sur une empreinte crypt (yescrypt, SHA-512…), un mot de passe non factice, un
  UUID non factice, une IP ou une MAC hors plages de documentation, un nom
  d'hôte non autorisé, un numéro de série, ou un motif personnel connu.
  `check-anonymized.sh --self-test` vérifie le script lui-même (12 cas
  fautifs, un cas propre). Des motifs personnels supplémentaires peuvent
  être fournis hors dépôt par `GLFOS_CC_PERSONAL_PATTERNS=<fichier>`. Le nom
  d'hôte réel du système d'origine n'est connu du script que par son
  empreinte SHA-256 (`FORBIDDEN_SHA256`, complétée par
  `GLFOS_CC_FORBIDDEN_SHA256`) : il n'apparaît dans aucun fichier du dépôt.
- Tous les `.nix` du corpus passent `nix-instantiate --parse` (vérifié à la
  constitution du corpus). Les sorties **générées** par les anciennes
  applications qui ne le passent pas sont signalées dans `expected/`
  (champs `*_parses: false`).
- Les fichiers ne sont jamais modifiés une fois commités : une variante
  nouvelle est un nouveau fichier (les résultats attendus y font référence
  par leur chemin).

## Organisation

| Dossier | Contenu |
|---|---|
| `configuration/` | `/etc/nixos/configuration.nix` |
| `flake/` | `/etc/nixos/flake.nix` |
| `customConfig-default/` | `/etc/nixos/customConfig/default.nix` |
| `firewall/` | `customConfig/firewall.nix` (nix-firewall-mngt) |
| `samba/` | `customConfig/samba.nix`, `samba_setup.nix`, `samba-server.nix` (glfos-nix-samba) |
| `hardware-configuration/` | `/etc/nixos/hardware-configuration.nix` (nix-disk) |
| `customized/` | `/etc/nixos/customized.nix` (glf-customizer) |
| `customizer-state/` | `/etc/nixos/glf-customizer-state.nix` (glf-customizer) |
| `scx/` | `/var/lib/glf-scx/config.toml` (glf-scx) |
| `customizer-catalog/` | `/etc/glf/customizer/catalog.json` et `advanced.json` (fournis par glf-os) |
| `lsblk/` | sortie de `lsblk --json -b -o NAME,PATH,TYPE,SIZE,FSTYPE,FSVER,LABEL,UUID,PARTUUID,PARTLABEL,MOUNTPOINTS,MODEL,SERIAL,RM,RO,PKNAME,TRAN` |
| `scenarios/` | entrées des tests de caractérisation (jeux de règles, listes de disques, partages) en JSON |
| `expected/legacy/<application>/` | résultats de l'ancienne application, produits par `tools/legacy-harness/run.sh` |

Origines : **réel** = fichier d'un système GLF OS installé (copié par
l'utilisateur dans son dossier de référence ou lu dans `/etc/nixos`), puis
anonymisé ; **généré** = écrit par le code de l'ancienne application via le
harnais (copié depuis `expected/legacy/…`) ; **construit** = écrit à la main
pour un cas difficile.

### `configuration/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `glfos-gnome-mini-nvidia-anon.nix` | réel (GLF OS 26.05, installeur actuel), anonymisé | GNOME mini, NVIDIA Prime, `imports = [ ./hardware-configuration.nix ./customConfig ]` sur plusieurs lignes avec commentaire, `hashedPassword` utilisateur et root, `networking.hostName` à surcharger par le panneau À propos |
| `plasma-standard-amd-initialhashed.nix` | construit d'après le réel | Plasma standard, AMD, LUKS, `initialHashedPassword` |
| `without-customConfig-import.nix` | construit | ancienne installation sans import de `./customConfig` : à signaler au lancement (§4.6) |
| `customConfig-import-unusual-format.nix` | construit | import par `./customConfig/default.nix`, commentaires dans la liste, `glf.environment = { … }` en attrset, `users.users."glfuser"` entre guillemets |

### `flake/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `glfos-schema2-main.nix` | réel | `# GLF-FLAKE-SCHEMA: 2`, `nixosConfigurations."GLF-OS"` entre guillemets, canal `main`, `customized.nix` câblé |
| `glfos-schema2-testing.nix` | réel modifié | canal `testing` : `glf.url` en `?ref=testing`, `glf-channels.url` = `channels-glfos/testing-channels.git?ref=main` (URL de glf-customizer et glf-update 1.5.0) |
| `glfos-schema2-develop-unsupported.nix` | réel modifié | canal non pris en charge (`develop`) |
| `glfos-schema2-without-customized.nix` | réel modifié | `customized.nix` pas encore câblé dans `modules` |
| `glfos-schema3-unknown.nix` | réel modifié | schéma inconnu : le Control Center ne doit pas écrire |
| `legacy-no-schema-unquoted-attr.nix` | construit | pas d'en-tête de schéma, `nixosConfigurations.GLF-OS` sans guillemets, `glf.url` sans `?ref` |
| `custom-attr-name.nix` | construit | attribut renommé (`"glf-host"`), autre sortie `formatter.${system}` |

### `customConfig-default/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `user-real-let-in-android-godot.nix` | réel (fichier de l'utilisateur) | `let … in` conséquent, `''` multilignes avec `${…}`, `systemd.user.tmpfiles`, bloc de commentaires de l'installeur, repère `# Add your custom configuration here ↓`, **aucun `imports`** |
| `installer-like-no-let.nix` | construit d'après le réel | forme de l'installeur sans `let` (arguments sur plusieurs lignes) |
| `installer-like-let-in.nix` | construit | forme de l'installeur avec `let … in` |
| `imports-literal-list.nix` | construit | `imports` liste littérale avec commentaire : ajout en tête |
| `imports-empty-inline.nix` | construit | `imports = [];` vide sur une ligne, en fin d'attrset |
| `imports-computed.nix` | construit | `imports` calculé (`++ lib.optional`) : pas de modification automatique |
| `body-mkmerge.nix` | construit | corps en `lib.mkMerge` : pas de modification automatique |
| `unusual-formatting-traps.nix` | construit | tabulations, commentaire bloc avec accolades, `imports = [ ./samba.nix ]` **dans une chaîne** et dans un commentaire, `let … in {` sur une ligne |
| `networking-firewall-in-default.nix` | construit | ports ouverts à la main (`networking.firewall.allowed*`) : nix-firewall-mngt les supprime |
| `already-glf-apps.nix` | construit | ligne `./GLF-Apps` déjà présente : insertion idempotente |
| `legacy-after-nfm-installer-no-let.nix` | généré (nix-firewall-mngt `inject_firewall_import`) | état après l'ancien pare-feu : `imports = [ ./firewall.nix ];` créé en tête |
| `legacy-after-nfm-imports-literal.nix` | généré (idem) | `./firewall.nix` ajouté en fin d'une liste existante |
| `legacy-after-nix-samba-installer-no-let.nix` | généré (glfos-nix-samba `fix_requirements`) | `imports=[ ./samba.nix ./samba_setup.nix ./samba-server.nix ];` ajouté **à la fin** du fichier, après le repère |
| `legacy-after-nfm-and-nix-samba.nix` | généré (pare-feu puis samba) | imports des deux anciennes applications mélangés, indentation cassée : cas de migration |

### `firewall/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `nfm-generated-custom-mixed.nix` | généré (scénario `custom-mixed`) | format exact écrit par nix-firewall-mngt 1.0.9, commentaires `# nfm:rule:<nom>:<proto>:<ports>` |
| `nfm-generated-all-presets.nix` | généré (scénario `all-presets`) | tous les presets + `docker0` |
| `nfm-names-custom.nix` | construit (format nfm) | noms personnalisés, TCP+UDP (`both`) en plage, ports multiples nommés |
| `nfm-name-with-colon-and-accents.nix` | construit | nom contenant `:` (perdu), accents, `#` |
| `nfm-both-incomplete.nix` | construit | commentaire `both` dont la moitié UDP manque, port en double |
| `hand-written-presets-no-nfm.nix` | construit | fichier sans commentaires `# nfm:` : reconnaissance des presets |
| `dotted-unusual-formatting.nix` | construit | notation pointée, listes multilignes avec commentaires |
| `enable-trap-other-service.nix` | construit | un autre `enable = false;` avant celui du pare-feu |
| `disabled.nix` | construit (format nfm) | pare-feu désactivé |
| `trusted-interfaces-only.nix` | construit (format nfm) | interfaces de confiance seules |
| `empty-module.nix` | construit | module vide `{ }` |

### `samba/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `nix-samba-generated-remote-shares.nix` | généré (scénario `remote-shares`, formaté par `nixfmt`) | deux partages CIFS, identifiants, automount, délais, chemin avec espace |
| `nix-samba-generated-creds-under-etc-nixos.nix` | généré | `credentials=/etc/nixos/smb-credentials` (fuite dans le store, §2.5) : déplacement à proposer |
| `nix-samba-generated-server-dedicated-user.nix` | généré (scénario `local-shares`) | `samba-server.nix` : invité, utilisateurs choisis, compte dédié (`users.users`, groupe `nix-samba-share`, service `nix-samba-pending-passwords`) |
| `samba_setup.nix` | recopié du texte de `requirements_domain.py` | `cifs-utils` + wrapper `mount.cifs` : utilise `pkgs` et `lib`, donc **illisible** par l'ancienne lecture à arguments factices |
| `samba-initial-empty.nix` | recopié du texte de `requirements_domain.py` | `{}` (créé vide par l'ancienne application) |
| `samba-server-initial.nix` | recopié du texte de `requirements_domain.py` | serveur initial `services.samba.enable = true;` |
| `samba-hand-edited-uses-lib.nix` | construit | `lib.mkIf` : l'ancienne application repart d'une configuration vide |
| `samba-mixed-non-cifs.nix` | construit | montage NFS au milieu : ignoré à la lecture, donc perdu à la réécriture |

### `hardware-configuration/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `glfos-real-ext4-anon.nix` | réel (`nixos-generate-config`), anonymisé | `/` ext4, `/boot` vfat avec `fmask/dmask`, `swapDevices = [ ]` |
| `nix-disk-written-fs-types.nix` | généré (nix-disk, scénario `fs-options-per-type`) | montages écrits par nix-disk : un par système de fichiers, blocs critiques déplacés en fin de fichier, lignes vides laissées |
| `nix-disk-written-multiple-mounts.nix` | généré (scénario `multiple-mount-points`) | trois points de montage pour une partition |
| `separate-nix-boot-efi-home-swap.nix` | construit | `/boot/efi`, `/nix`, `/home` séparés, swap sur partition |
| `btrfs-subvolumes-same-device.nix` | construit | sous-volumes btrfs (`/`, `/home`, `/nix` sur le même périphérique) |
| `luks-root.nix` | construit | racine LUKS (`/dev/mapper/…`) |
| `dotted-style-trap.nix` | construit | montage en notation pointée et montage par étiquette (`by-label`) |

### `customized/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `glf-customizer-0.3-real-advanced.nix` | réel (glf-customizer 0.3.x) | région gérée `lib.mkMerge` + `lib.optionalAttrs (lib.hasAttrByPath …)`, section `# advanced` |
| `glf-customizer-0.2-real-catalog-backup.nix` | réel (sauvegarde `.bak.glf-catalog-…`) | région sans mode avancé |
| `glf-customizer-0.1-flat-region.nix` | construit d'après glf-customizer `59b1044` | région « plate » (`glf.profile = …;` directement), en-tête `{ lib, ... }:` sans `options` |
| `glf-customizer-0.3.0-region-hostname-accounts.nix` | construit d'après les tests de 0.3.0 | nom de machine et comptes dans la région gérée |
| `glf-customizer-0.3-persistent-hostname-accounts.nix` | construit d'après `render_persistent` (0.3.1) | seconde région `persistent` : `imports = [ ({ lib, ... }: { … }) ]`, `hashedPasswordFile`, `extraGroups` seul |
| `hand-edited-outside-region-foreign-imports.nix` | construit | réglages et `imports` hors région, région modifiée à la main |
| `no-markers.nix` | construit | aucun marqueur : glf-customizer remplace tout le fichier |

### `customizer-state/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `v1-real-advanced.nix` | réel | `glf-customizer-state-v1` avec bloc `advanced` |
| `v1-without-advanced.nix` | réel modifié (bloc `advanced` retiré) | format de fc7d91f (0.1.x) |
| `v1-advanced-accounts-hostname.nix` | construit d'après les tests de 0.3.x | comptes gérés, groupes, nom de machine |
| `v1-escaped-values-unknown-app.nix` | construit | application inconnue (retour arrière), valeur échappée `\"` et `\${` |
| `v2-future-format.nix` | construit | format futur : à refuser sans réécrire |
| `missing-format.nix` | construit | clé `format` absente |

### `scx/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `glf-scx-written-lavd-gaming.toml` | construit d'après `BootChoice::to_toml` | format exact écrit par glf-scx |
| `sched-only-no-mode.toml` | construit | mode absent (défaut `Auto`) |
| `unknown-scheduler.toml` | construit | ordonnanceur hors liste : refusé |
| `lowercase-mode.toml` | construit | mode en minuscules (non reconnu) |
| `scx-loader-upstream-format.toml` | construit | format complet de `scx_loader` avec sections `[scheds.*]` et commentaires en fin de ligne |
| `empty.toml` | construit | fichier vide |

### `lsblk/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `glfos-laptop-real-anon.json` | réel, anonymisé | NVMe partitionné (`/` monté deux fois : `/nix/store` et `/`), **disque entier formaté sans table de partitions** (ext4 sur `/dev/sda`), zram |
| `constructed-multi-disk-luks-ntfs-usb.json` | construit | LUKS (`type: crypt` enfant d'une partition), NTFS avec étiquette à espace, btrfs monté deux fois, partition réservée sans système de fichiers, clé USB amovible, lecteur optique |

### `customizer-catalog/`

| Fichier | Origine | Ce qu'il illustre |
|---|---|---|
| `catalog.json` | réel (glf-os, généré depuis `catalog.nix`), clés triées | profils, bureaux, groupes et applications : source de vérité du panneau Personnalisation |
| `advanced.json` | réel (glf-os), clés triées | mode avancé : réglages `enum` (mises à jour, animation de démarrage), `text` (nom de machine, motif), `accounts` |
| `advanced-without-accounts.json` | réel, entrée `accounts` retirée | utilisé par le harnais : avec l'entrée `accounts`, glf-customizer lit le vrai `/etc/passwd` (non substituable côté root) |

## Résultats attendus des anciennes applications (`expected/legacy/`)

Produits par `tools/legacy-harness/run.sh` (voir son README). Chaque dossier
contient un `_meta.json` (version et commit de l'application d'origine).
Ces résultats **figent le comportement actuel, bogues compris** : un écart du
Control Center est soit une parité à corriger, soit un changement voulu à
justifier (spec §6) dans `docs/TEST_PARITY.md`.

| Application | Sous-dossiers |
|---|---|
| `nix-firewall-mngt/` | `parse/` (lecture de chaque `firewall/*.nix`, réécriture sans changement, relecture, stabilité), `generate/` (Nix écrit pour chaque `scenarios/firewall/*.json`), `inject-import/` (import `./firewall.nix` dans chaque `customConfig-default/*.nix`), `presets.json` |
| `nix-disk/` | `parse/` (lecture des `fileSystems` de chaque `hardware-configuration/*.nix` et réécriture sans disque), `write/` (Nix écrit pour chaque `scenarios/disk/*.json`, relecture, partitions manquantes) |
| `glf-scx/` | `parse/` (lecture de chaque `scx/*.toml` et réécriture), `format.json` (fichier écrit pour chaque ordonnanceur × mode, numéros D-Bus des modes) |
| `glf-customizer/` | `parse-customized/` (lecture de chaque `customized/*.nix`, avec et sans catalogue avancé), `parse-state/` (lecture et réécriture de chaque `customizer-state/*.nix`), `apply-dry-run/` (`customized.nix` et état écrits par `--apply --dry-run` pour chaque `scenarios/customizer/*.json`) |
| `glfos-nix-samba/` | `parse/` (lecture `nix eval` de chaque `samba/*.nix`, dépôts du domaine, réécriture), `generate/` (`scenarios/samba/*.json`), `requirements/` (imports dans chaque `customConfig-default/*.nix`) |

### Comportements notables relevés (à trancher dans le portage)

nix-firewall-mngt 1.0.9 :
- `enable` est lu sur le **premier** `enable = …;` du fichier, quel que soit l'attribut (`enable-trap-other-service` : pare-feu lu « désactivé »).
- Les règles **désactivées** ne sont pas écrites : elles disparaissent au prochain chargement.
- Une règle à ports multiples hors preset (`Multi` 3000,3001,3002) est relue en trois règles `TCP 3000`… : nom perdu. Idem pour TCP+UDP sur ports multiples.
- Une plage TCP et la même plage UDP sans commentaire `both` ne sont pas fusionnées (`TCP 1714-1764` et `UDP 1714-1764`, pas « KDE Connect »).
- Un nom contenant `:` est perdu (`Serveur: web` → `TCP 8443`).
- Aucun échappement : un guillemet dans un nom d'interface produit un Nix invalide (`special-characters`, `generated_nix_parses: false`).
- Règles en double : la seconde prend le nom de la première (`Plage A bis` → `Plage A`), plage écrite deux fois.
- `inject_firewall_import` supprime les `networking.firewall.allowed*` de `default.nix`, ajoute l'import après la **deuxième** accolade ouvrante du fichier (faux sur `lib.mkMerge`, sur `imports-empty-inline` et sur `unusual-formatting-traps` : Nix invalide).

nix-disk 2.3.5 :
- Options : `defaults nofail x-gvfs-show` ; btrfs `+ compress=zstd` ; `ntfs`/`ntfs3` `+ uid=1000 gid=100 umask=022` ; système de fichiers inconnu → `fsType = "auto"`.
- Points critiques : `/`, `/boot`, `/boot/efi`, `/nix`, `/nix/store` (blocs conservés et déplacés en fin de fichier). Tout autre `fileSystems` absent de la liste est **supprimé** (`/home` séparé, sous-volume `@home`).
- La réécriture laisse des lignes vides à la place des blocs retirés.
- Notation pointée : lecture fausse (`/srv/backup` attribué au périphérique `by-label` suivant) et réécriture qui supprime des montages.
- Aucun échappement des points de montage (guillemet → Nix invalide).

glfos-nix-samba :
- À la relecture, les options imposées (`_netdev`, `file_mode=0775`, `dir_mode=0775`, `nofail`, `x-gvfs-hide`) sont **ajoutées une seconde fois** (`samba-mixed-non-cifs` : options en double après un enregistrement).
- Un fichier qui utilise `lib`/`pkgs` (`samba_setup.nix`, `samba-hand-edited-uses-lib.nix`) ne s'évalue pas : configuration **vide** + copie de secours dans `/tmp` (interceptée par le harnais).
- Montages non CIFS ignorés à la lecture, donc supprimés à la réécriture.
- Imports ajoutés **en fin de fichier**, hors de l'attrset, ou ligne à ligne dans la liste existante.

glf-scx 0.1.0 :
- Lecture ligne à ligne `clé = valeur` : un commentaire en fin de ligne rend le fichier illisible (`scx-loader-upstream-format`) ; une clé `default_mode` dans une section `[scheds.*]` écraserait le mode.
- Mode inconnu ou en minuscules → `Auto` ; ordonnanceur hors liste → fichier ignoré.

glf-customizer :
- Un `customized.nix` sans marqueurs est **entièrement remplacé** par le modèle (`no-markers-replaced`).
- Une ancienne région « plate » (0.1) est convertie et `options` est ajouté à l'en-tête des arguments.
- Le `imports` hors région bloque l'écriture du nom de machine (code 2) ; sans nom de machine, la réécriture est faite et laisse `imports`, `environment…` et `config = lib.mkMerge` côte à côte au premier niveau : Nix valide syntaxiquement, mais module NixOS refusé à l'évaluation (`hand-edited-region-preserved-outside`).
- L'état durable garde les clés inconnues du catalogue (retour arrière) ; un format plus récent est refusé (code 1) sans réécriture.
- Le nom de machine va dans la région `persistent`, par `imports = [ ({ lib, ... }: { networking.hostName = lib.mkForce "glf-laptop"; }) ]`.

## Limites

- nix-disk `get_disks` (lecture de `/proc/partitions`, `lsblk`, `blkid` sur la
  vraie machine) n'est pas caractérisée : les scénarios donnent directement
  la liste de disques que l'interface construirait.
- nix-disk résout les liens symboliques des chemins `device` qui existent sur
  la machine qui lance le harnais : le corpus utilise des UUID factices,
  inexistants, pour que le résultat ne dépende pas de la machine.
- glf-customizer : la création et la suppression de comptes lisent le vrai
  `/etc/passwd` côté root (aucune substitution possible) ; elles ne sont pas
  caractérisées ici (elles le sont par `tests/apply_dry_run.rs` de
  l'application, à porter, voir `docs/TEST_PARITY.md`).
- glfos-nix-samba : la lecture passe par `nix eval` (nix du système) et la
  génération par `nixfmt` (nixpkgs du registre) ; une version différente de
  `nixfmt` peut changer la mise en forme.
