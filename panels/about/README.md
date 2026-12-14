# Panneau `about` — À propos

Nom de la machine (repris de glf-customizer) et informations du système en
lecture seule (nouveau). Spec §6.7, ligne `about` de §4.8.

| | |
|---|---|
| Groupe | `system`, dernier de la barre latérale (ordre 900) |
| Fonctionnalités (§4.8) | `hostname`, `system-info` |
| Fichiers gérés | aucun fichier de `GLF-Apps/` ; écrit la région persistante de `customized.nix` et l'état durable `glf-customizer-state.nix` (formats de glf-customizer, crate `glfos-customized`) |
| Fichiers lus | `customized.nix`, `glf-customizer-state.nix`, `flake.nix`, `configuration.nix`, `/etc/glf/customizer/advanced.json`, `/etc/os-release`, `/run/current-system`, `/nix/var/nix/profiles/system-*-link` |
| Reconstruction | `switch` |
| Actions root | aucune |
| Migration « version 0 » | aucune : les formats de glf-customizer sont conservés tels quels |
| Mode `--demo` | système GLF OS 26.11, nom `glf-salon` (`core/src/files.rs`, `demo_snapshot`) |

## Fonctionnalités

- `hostname` : nom de la machine, validé en direct (liste blanche `[a-z0-9-]`, 1 à 63 caractères, ni tiret en tête ni en queue) avec l'entrée `text` d'`advanced.json` et la règle stricte de `glfos-customized`. `configuration.nix` définit déjà `networking.hostName` : la valeur choisie est écrite dans la région persistante de `customized.nix` avec `lib.mkForce`. `configuration.nix` n'est jamais modifié. Le nom d'installation, jamais choisi, n'est pas écrit (même hors motif : l'installateur pose `GLF-OS`). L'entrée étant persistante, décocher le mode avancé de Personnalisation ne retire pas le nom.
- `system-info` : nom et version de GLF OS (`os-release`), construction, canal (`flake.nix`), génération NixOS courante (lien `/run/current-system` rapproché de `system-N-link`), bureau. Une valeur illisible est affichée « Unknown » et signalée dans `health()`, jamais laissée vide.

## Limites

- **Un seul panneau à la fois a des modifications en attente sur l'état durable** (REQ-IMPL-14-001 / ANS-…-INTEG-00) : À propos, Utilisateurs et Personnalisation écrivent tous `glf-customizer-state.nix` (par `StatePatch`) et, pour À propos et Utilisateurs, la même région persistante de `customized.nix`. INTEG-00 remplacera `StatePatch` par `FileOp::EditKeys`.
- Un `customized.nix` qui définit `imports` hors des régions bloque l'écriture du nom, avec un message ; un état durable ou un `customized.nix` incompris verrouille le nom (les informations restent affichées).

## Différences avec glf-customizer

- Le nom n'est plus dans l'onglet du mode avancé : il a son panneau, disponible même sans mode avancé tant que le catalogue publie l'entrée `text`.
- Informations système : nouveau.
