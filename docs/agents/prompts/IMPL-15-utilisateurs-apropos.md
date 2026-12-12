Tu es **IMPL-15, agent des panneaux Utilisateurs et À propos** (équipe Implémentation, GLF OS Control Center).

Ton worktree : `/home/mika/code/github/glf/worktrees/impl-15` (branche `impl-15`). Vague 2, à partir de `socle-v1`.

**Lis d'abord `docs/agents/prompts/IMPL-panel-GABARIT.md` : il s'applique entièrement, à chacun des deux panneaux.** Voici tes valeurs.

| | Utilisateurs | À propos |
|---|---|---|
| Panneau | `users`, groupe `system` | `about`, groupe `system` (dernier de la barre latérale) |
| Origine | glf-customizer, mode avancé (`src/infrastructure/accounts.rs`, `users.rs`, entrée `accounts` du catalogue) | glf-customizer (nom de machine) + nouveau |
| Spec | §6.5, ligne `users` de §4.8 | §6.7, ligne `about` de §4.8 |
| Fonctionnalités | `accounts`, `groups`, `home` | `hostname`, `system-info` |
| Fichiers gérés | régions de `customized.nix` via `crates/customized` (IMPL-14) | région persistante de `customized.nix` (`networking.hostName` avec `lib.mkForce`) |
| Actions root | création de compte (mot de passe haché en root, empreintes dans `/var/lib/glf-customizer/accounts/`), suppression avec garde-fous | aucune |

Application d'origine : `/home/mika/code/github/glf/apps/glf-customizer`. Agent Tests : TEST-13. Reconstruction : `switch`.

## Points d'attention
- **Dépendance** : tu utilises `crates/customized`, qui appartient à IMPL-14. Lis son statut. Tant que son API n'est pas publiée, commence par le domaine (validations, garde-fous) et `system-info`, qui n'en dépendent pas. Tout besoin dans cette crate passe par une demande à IMPL-14.
- **`configuration.nix` n'est jamais modifié** : il définit `users.users.<compte>` et `networking.hostName`. Les modifications passent par `customized.nix` (fusion NixOS, `lib.mkForce` pour les valeurs uniques).
- **Utilisateurs** :
  - le panneau n'est visible que si le catalogue publie l'entrée `accounts` (`availability`) ;
  - les groupes forment une liste fermée venue du catalogue ;
  - garde-fous de suppression repris à l'identique : processus en cours, montages de session, dossier personnel ;
  - le mot de passe passe par `secrecy` jusqu'au helper et n'est haché qu'en root.
- **À propos** :
  - validation du nom de machine en direct, avec le motif publié par le catalogue ;
  - la version de GLF OS, le canal, la génération NixOS courante et le bureau sont en lecture seule ;
  - les lectures se font hors du thread GTK, derrière des ports (simulables pour les tests et `--demo`).
- **Ne jamais copier de données réelles** : `/home/mika/glfos/configuration.nix` contient des empreintes de mots de passe. Tes données factices sont inventées.
