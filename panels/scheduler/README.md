# Panneau `scheduler` : Processeur

Portage de **glf-scx** 0.1.0 (ordonnanceur sched-ext, `scx_loader`).

| | |
|---|---|
| Rôle | Activer un ordonnanceur sched-ext, choisir son mode, et le relancer au démarrage |
| Groupe | `system` (ordre 500) |
| Fonctionnalités (§4.8) | `live` (`scx_loader` par D-Bus), `boot` (ordonnanceur au démarrage), `shared/` (liste des ordonnanceurs, modes, format du fichier de démarrage) |
| Fichiers gérés | aucun fichier `.nix` ; le panneau ne contribue **pas** à la reconstruction |
| Fichier écrit | `/var/lib/glf-scx/config.toml`, par les actions du helper (même chemin et même format que glf-scx) |
| Actions root | `SetBootScheduler`, `ClearBootScheduler` (immédiates, `core/src/privileged.rs`) |
| Reconstruction | aucune (réglages immédiats, §3.3 et §5.6) |
| Migration « version 0 » | aucune : fichier, chemin et format inchangés, rien à convertir |
| Mode `--demo` | LAVD actif en mode Jeu, choix de démarrage enregistré ; `GLFOS_CC_DEMO=scx-missing`, `scx-kernel` ou `scx-denied` simulent `scx_loader` absent, noyau sans sched-ext, refus de polkit |

## Fonctionnement

- **Réglages immédiats** : chaque réglage agit au clic, sans passer par la barre des modifications en attente. L'interface les marque « Applied immediately » (`ui-kit`). `has_pending_changes()` est toujours faux, `contribution()` toujours vide.
- **`live`** : l'état affiché est celui relu de `scx_loader` (il n'émet pas `PropertiesChanged`) : relevé toutes les 2 s **seulement quand le panneau est visible**, relecture après 1,5 s à la suite d'un changement. `scx_loader` gère lui-même polkit : l'appel D-Bus se fait directement, derrière le port `SchedulerService` (client `glfos_system::dbus`, simulable).
- **`boot`** : le fichier est lu sans droits ; l'écriture passe par le helper (sous-commande `immediate`, une seule authentification polkit). Un choix de démarrage enregistré suit les changements faits dans `live`, comme dans glf-scx.
- **Prérequis manquants** (`health()`, le panneau reste visible avec une explication) : noyau sans sched-ext, `scx_loader` absent. Un fichier d'état du noyau ou de démarrage illisible met le panneau en `Degraded`.
- Le handler du helper (`SchedulerHandler`) absorbe `glf-scx-boot` : mêmes validations (liste fermée des ordonnanceurs, noms de modes).

## Différences avec glf-scx

- Plus de fenêtre propre : une page du Control Center, styles de `ui-kit` à la place de la feuille CSS.
- Plus d'exécutable `glf-scx-boot` ni de règle polkit propre : le helper commun et sa règle.
- Le bouton « Turn back on at startup » reste grisé tant qu'aucun ordonnanceur ne tourne (comme avant) ; un fichier de démarrage d'un autre format est signalé (il serait remplacé).
- Le menu « À propos » propre disparaît (page À propos du Control Center).

## Organisation

- `core/` (`glfos-panel-scheduler`, sans GTK) : `lib.rs` assemble, `change.rs` relie `live` et `boot`, `privileged.rs` est le handler du helper.
- `ui/` (`glfos-panel-scheduler-ui`) : `lib.rs` (page d'accueil et explication d'un problème), `hub.rs` (tâches hors du thread GTK, relevé périodique), une page par fonctionnalité.
- `data/` : fragment `.desktop`, icônes des cartes de mode.
