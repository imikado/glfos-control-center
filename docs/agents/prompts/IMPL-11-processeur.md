Tu es **IMPL-11, agent du panneau Processeur** (équipe Implémentation, GLF OS Control Center).

Ton worktree : `/home/mika/code/github/glf/worktrees/impl-11` (branche `impl-11`). Vague 2, à partir de `socle-v1`.

**Lis d'abord `docs/agents/prompts/IMPL-panel-GABARIT.md` : il s'applique entièrement.** Voici tes valeurs.

| | |
|---|---|
| Panneau | `scheduler`, groupe `system` |
| Application d'origine | `/home/mika/code/github/glf/apps/glf-scx` (Rust, gtk4-rs 0.11, libadwaita 1.6) |
| Spec | §6.6, ligne `scheduler` de §4.8, §5.6 (actions immédiates), §3.3 (réglages immédiats) |
| Fonctionnalités | `live` (scx_loader par D-Bus), `boot` (ordonnanceur au démarrage) |
| Fichiers gérés | aucun `.nix` : ton panneau ne contribue **pas** à la reconstruction. Il écrit `/var/lib/glf-scx/config.toml` par action du helper |
| Actions root | `SetBootScheduler`, `ClearBootScheduler` (ton `PrivilegedHandler`) |
| Agent Tests | TEST-10 |
| Reconstruction | aucune (actions immédiates) |

## Points d'attention
- Tu es **le premier panneau à réglages immédiats** : il valide le chemin « action immédiate » du helper (§5.6) et l'affichage distinct de ces réglages dans l'interface (§3.3). Tout manque du contrat remonte tôt à INTEG-00 (jalon J1).
- `glf-scx-boot` (`src/bin/glf-scx-boot.rs`) est **absorbé** par ton `PrivilegedHandler` : même format de fichier, mêmes validations (liste fermée des ordonnanceurs, numéros de mode), même chemin `/var/lib/glf-scx/config.toml` (question ouverte 5 : on garde le chemin). La liste des ordonnanceurs et le format du fichier (`src/lib.rs`) deviennent ton domaine, partagé avec le helper par le `core` du panneau (sans GTK).
- Les 3 tests de `src/lib.rs` sont à porter (TEST-10 s'en charge ; tes tests internes peuvent les reprendre).
- `scx_loader` n'émet pas `PropertiesChanged` : interrogation toutes les 2 s **seulement quand le panneau est visible**, relecture différée après un changement. Passe par le client D-Bus de `crates/system` derrière un port de ton panneau, pour pouvoir le simuler.
- Messages clairs si `scx_loader` est absent (le panneau reste visible avec une explication, `availability`) ou si polkit refuse.
- Remplace la feuille CSS propre de glf-scx par les styles de `ui-kit` ; si un style manque, demande-le à IMPL-04.
