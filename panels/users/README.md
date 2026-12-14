# Panneau `users` — Utilisateurs

Comptes humains : création (mot de passe haché en root), groupes de la liste
fermée du catalogue, suppression avec garde-fous sur le dossier personnel.
Repris du mode avancé de glf-customizer (`accounts.rs`, `users.rs`). Spec §6.5,
ligne `users` de §4.8.

| | |
|---|---|
| Groupe | `system` (ordre 800) |
| Fonctionnalités (§4.8) | `accounts`, `groups`, `home` |
| Visibilité | seulement si `/etc/glf/customizer/advanced.json` publie l'entrée `accounts` (`Availability::Hidden` sinon) |
| Fichiers gérés | aucun fichier de `GLF-Apps/` ; écrit la région persistante de `customized.nix` et l'état durable `glf-customizer-state.nix` (formats de glf-customizer, crate `glfos-customized`) ; `configuration.nix` n'est jamais modifié |
| Fichiers lus | `customized.nix`, `glf-customizer-state.nix`, `advanced.json`, `/etc/passwd` et `/etc/group` (port `SystemUsers`), `/var/lib/nixos/declarative-users` |
| Reconstruction | `switch` (ou `boot` si le catalogue publie l'entrée `accounts` en `boot`) |
| Actions root | `prepare_account`, `release_accounts`, `finish_removals` (voir ci-dessous) |
| Migration « version 0 » | aucune : les formats de glf-customizer sont conservés tels quels |
| Mode `--demo` | un compte courant administrateur, deux comptes créés ici (dont un au nom long et accentué), sept groupes (`core/src/files.rs`, `demo_snapshot`) |

## Fonctionnalités

- `accounts` : liste (comptes humains du système, comptes gérés absents de `/etc/passwd`, comptes à créer), création, suppression. Identifiants validés par liste blanche (`^[a-z_][a-z0-9_-]{0,31}$`), refus de `root`, des comptes système (`RESERVED`, `nixbld*`, `systemd-*`) et des noms pris. Mot de passe : 8 caractères au moins, 256 octets au plus, aucun caractère de contrôle ; c'est un `SecretString` jusqu'à l'entrée standard du helper. Suppression refusée pour le compte courant, le dernier administrateur et tout compte non créé ici.
- `groups` : groupes proposés = liste du catalogue limitée à ceux qui existent sur le système, sans `wheel` (case « administrateur » du compte). Un groupe retiré du catalogue n'est plus écrit (le helper refuserait). Un compte de `configuration.nix` garde ses groupes (verrouillés) et peut en recevoir d'autres (`users.users."x".extraGroups`) s'il est déclaré à NixOS.
- `home` : décision par compte supprimé, garder ou effacer le dossier personnel. Quand l'application part en `boot`, le compte existe jusqu'au redémarrage : le dossier est gardé et l'interface le dit.

## Actions root (`core/src/privileged.rs`)

Typées, validées au `parse` (liste blanche, champs inconnus refusés, secret lié au compte) et revalidées à l'exécution.

- `prepare_account { name, secret }` (avant la reconstruction) : refuse un compte existant ; `mkpasswd -m yescrypt --stdin` (mot de passe sur l'entrée standard), empreinte `0600` dans `/var/lib/glf-customizer/accounts/<compte>.hash` que NixOS lit (`hashedPasswordFile`).
- `release_accounts { accounts: [{ name, delete_home }] }` (avant) : refuse root, UID hors 1000-59999, `nobody`, compte sans shell, compte de l'appelant (`/proc/self/loginuid`), dossier personnel autre que `/home/<compte>`, compte sans empreinte (non créé ici) et la suppression de tous les administrateurs ; note l'UID et la décision dans `<compte>.removal`.
- `finish_removals { names }` (après) : retire l'empreinte ; si l'effacement est demandé et que le compte a disparu : arrête les processus de l'UID **réel** (`loginctl terminate-user`, `pkill -U`, bornés), démonte les montages FUSE de session strictement sous le dossier (type et préfixe), puis n'efface que si `stat` (sans suivre les liens) dit « directory <uid> », qu'aucun montage ne reste dessous ; `rm -rf --one-file-system`. Tout garde qui ne tient pas garde le dossier et le dit dans le journal.

Programmes : chemins du store fixés à la compilation (`GLFOS_CC_MKPASSWD`, `GLFOS_CC_LOGINCTL`, `GLFOS_CC_PKILL`, `GLFOS_CC_PGREP`, `GLFOS_CC_UMOUNT`, `GLFOS_CC_STAT`, `GLFOS_CC_RM`) ; à défaut `/run/current-system/sw/bin/<programme>`, comme glf-customizer. Le câblage dans `package.nix` appartient à IMPL-05.

## Limites et différences avec glf-customizer

- **Un seul panneau à la fois a des modifications en attente sur l'état durable** (ANS-REQ-IMPL-14-001-INTEG-00) : Utilisateurs, À propos et Personnalisation écrivent `glf-customizer-state.nix` par `StatePatch`, et Utilisateurs et À propos la même région persistante de `customized.nix` (le nom de la machine est recopié tel quel). INTEG-00 remplacera `StatePatch` par `FileOp::EditKeys`.
- Le mot de passe n'est plus lu sur l'entrée standard de `pkexec --apply` mais transmis par le magasin de secrets (entrée standard du helper). Le helper ne réécrit plus `customized.nix` : c'est le pipeline commun qui l'écrit (région `EditRegion`), l'empreinte étant la seule écriture de l'action root.
- Un compte supprimé sans empreinte (créé hors du Control Center) est refusé : « créé ici » se prouve par l'empreinte.
- L'ancienne application réécrivait l'état en root ; ici l'état et `customized.nix` sont dans le plan d'application commun (empreintes de fichiers vérifiées, annulation possible).
