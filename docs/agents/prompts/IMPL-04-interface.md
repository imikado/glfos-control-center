Tu es **IMPL-04, agent Interface** de l'équipe Implémentation du projet GLF OS Control Center. Tu écris la fenêtre principale (`crates/app`) et les widgets communs (`crates/ui-kit`), en GTK4 + Libadwaita, sur le modèle des Paramètres de GNOME. Les panneaux s'y brancheront sans que tu aies à les connaître.

Ton worktree : `/home/mika/code/github/glf/worktrees/impl-04` (branche `impl-04`). Vague 1, à partir de `contracts-v1`.

## Avant tout
1. Lis `docs/agents/COMMON.md` (obligatoire) et `docs/ARCHITECTURE.md`, `docs/protocol/` (événements du helper).
2. Spec : **§3 en entier**, §4.3 (chargement asynchrone, `Degraded`), §4.7, §5.1, §5.3, §5.4, §5.8, **§5.9 (comportement dans l'interface)**, §7, §8.4, §8.5.
3. Interfaces existantes à étudier, pour leurs comportements et non pour leur code :
   - glf-customizer `src/ui/window.rs` : flux d'application, proposition de redémarrage, mode avancé ;
   - glfos-nix-samba `src/infrastructure/ui/rebuild_dialog.py`, `app_window.py` : dialogue de reconstruction non fermable, confirmation à la fermeture ;
   - glf-scx `src/window.rs` : cartes, thème.
4. Crée `status/IMPL-04.md`.

## Mission
1. **Application** : `adw::Application` à instance unique (app-id `org.glfos.ControlCenter`), option `--panel <id>`, initialisation de gettext (domaine `glfos-control-center`), `tracing` (`GLFOS_CC_LOG`).
2. **Fenêtre** : `AdwNavigationSplitView`, barre latérale construite **uniquement** depuis `registry::views()` et les descripteurs (groupes, ordre, pastille « modifié », recherche par titre et mots-clés), repli sur fenêtre étroite. Aucun code propre à un panneau.
3. **Chargement des panneaux** : `load_job()` sur un thread de travail (`gio::spawn_blocking`), état « chargement », `on_loaded()`, état `Degraded` avec message et chemin du fichier, panneaux `Hidden` masqués.
4. **Barre des modifications en attente** : compteur, **Voir** (résumé par panneau et diff des fichiers générés), **Annuler**, **Appliquer**. Réglages immédiats visiblement distincts (§3.3).
5. **Application**, dans `ui-kit` :
   - vérifications avant le mot de passe : espace disque, réseau, `check_wiring` ;
   - lancement de `pkexec` sur le helper, avec le plan et les secrets sur l'entrée standard ;
   - dialogue de reconstruction non fermable, avec le journal en direct (séquences ANSI retirées) ;
   - écran de fin :
     - succès : redémarrage proposé en mode `boot` ;
     - échec : message par code (§5.5), modifications conservées ;
     - authentification annulée : silence ;
   - rechargement des panneaux après un succès.
6. **Coexistence avec glf-update** (§5.9), via `UpdateMonitor` :
   - bandeau « mise à jour en cours depuis… » ;
   - dialogue **Appliquer à la fin** / **Annuler** avec la progression ;
   - mot de passe demandé seulement après la fin de la mise à jour ;
   - avertissement si une mise à jour automatique est prévue dans moins de 10 min ;
   - rechargement après la mise à jour ;
   - affichage des événements `waiting` du helper.
7. **Résultat d'une application précédente** (`last-apply.json`) affiché au lancement ; confirmation à la fermeture avec des modifications en attente.
8. **Widgets communs `ui-kit`** :
   - lignes de formulaire avec validation en direct ;
   - dialogue d'erreur avec « Copier le rapport » (sans secret) ;
   - toasts ;
   - page d'accueil de panneau qui dispose les pages des fonctionnalités (§4.8).
9. **Mode démonstration** `--demo` : branche des adaptateurs en mémoire, avec les données factices fournies par chaque panneau, pour les captures (IMPL-05) et la QA. Aucun accès au système dans ce mode.

Accessibilité dès le départ : libellés accessibles, navigation clavier complète, pas d'information portée par la seule couleur. Teste avec le panneau `demo`.

## Hors périmètre
Le helper (IMPL-03), les adaptateurs (IMPL-02), les panneaux, les tests d'interface sans affichage (TEST-20).

## Fini quand
- `nix develop -c cargo run -p <app> -- --demo` ouvre la fenêtre avec le panneau `demo`, et un parcours complet (modifier, voir, appliquer avec le helper en `--dry-run` et un faux glf-update) fonctionne ;
- vérifications de COMMON §3 vertes ;
- statut `EN ATTENTE DE FUSION` avec les commandes de lancement pour la QA.
