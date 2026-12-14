# Panneau `network-shares` — Network Shares

> Généré par `cargo xtask new-panel network-shares --group network`. Complétez chaque
> rubrique : ce fichier sert de liste de vérification à la revue
> (`docs/ADDING_A_PANEL.md`, spec §8.8).

| | |
|---|---|
| Rôle | _à écrire_ |
| Groupe | `network` (ordre 500) |
| Fonctionnalités (§4.8) | `global` : _à écrire_ |
| Fichiers gérés | `customConfig/GLF-Apps/network-shares/settings.json`, `customConfig/GLF-Apps/network-shares/network-shares.nix` |
| Module généré | _à écrire_ (aujourd'hui : module vide) |
| Reconstruction | `switch` |
| Actions root | aucune |
| Migration « version 0 » | aucune |
| Mode `--demo` | système vierge (`core/src/files.rs`, `demo_snapshot`) |

## Organisation

- `core/` (`glfos-panel-network-shares`, sans GTK) :
  - `src/lib.rs` assemble les fonctionnalités et implémente `PanelBackend` ;
  - `src/<fonctionnalité>/domain/` : entités, validation, cas d'usage, **sans E/S** ;
  - `src/<fonctionnalité>/infrastructure/` : adaptateurs propres à la fonctionnalité ;
  - `src/files.rs` : lecture des fichiers (port `FileSystem`) ; `src/nix/` : générateur et lecteur.
- `ui/` (`glfos-panel-network-shares-ui`) : page d'accueil (`src/lib.rs`) et une page par fonctionnalité (`src/<fonctionnalité>/`).
- `data/` : fragment `.desktop` (`panel.desktop`), icônes propres au panneau (`icons/*.svg`, facultatif).

Ajouter une fonctionnalité : `cargo xtask new-feature network-shares <fonctionnalité>`.
Vérifier l'architecture : `cargo xtask check-architecture`.
