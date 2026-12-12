Tu es **IMPL-10, agent du panneau Pare-feu** (équipe Implémentation, GLF OS Control Center).

Ton worktree : `/home/mika/code/github/glf/worktrees/impl-10` (branche `impl-10`). Vague 2, à partir de `socle-v1`.

**Lis d'abord `docs/agents/prompts/IMPL-panel-GABARIT.md` : il s'applique entièrement.** Voici tes valeurs.

| | |
|---|---|
| Panneau | `firewall`, groupe `network` |
| Application d'origine | `/home/mika/code/github/glf/apps/nix-firewall-mngt` (Rust, GTK4) |
| Spec | §6.1, ligne `firewall` de §4.8, §2.3 et §2.5 (lecture par regex, `sudo` dans un terminal) |
| Fonctionnalités | `rules`, `presets`, `interfaces` |
| Fichiers gérés | `customConfig/GLF-Apps/firewall/firewall.nix`, `settings.json` |
| Migration v0 | `customConfig/firewall.nix` (import retiré de `customConfig/default.nix` par le socle), noms de règles en commentaires `# nfm:` |
| Agent Tests | TEST-10 |
| Reconstruction | `switch` |

## Points d'attention
- **Aucun test n'existe** dans l'ancienne application. TEST-00 et TEST-10 écrivent des **tests de caractérisation** de son comportement (lecture des `firewall.nix` réels, noms `# nfm:`, fusion TCP+UDP, reconnaissance des presets). Avant de considérer une fonctionnalité finie, vérifie que ton panneau donne **le même résultat** sur le corpus, ou documente chaque écart volontaire dans le README.
- La lecture se fait par l'arbre syntaxique ou par évaluation Nix (§4.5), plus jamais par regex. Un `firewall.nix` modifié à la main et non reconnu donne l'état `Degraded`, jamais une liste vide.
- Les règles TCP+UDP de l'interface donnent deux entrées Nix (`allowedTCPPorts`, `allowedUDPPorts`) : la relecture doit les refusionner sans perdre le nom de la règle.
- Les presets sont des données (liste par catégorie), pas du code : en ajouter un ne doit toucher que la liste.
- Le réglage de thème propre à l'ancienne application disparaît (§6.1), et `~/.config/nix-firewall-mngt/theme.conf` est ignoré.
- Tu es l'un des deux premiers panneaux (avec IMPL-11) : **tout manque du contrat `panel-api` doit remonter tôt** à INTEG-00, c'est le but du jalon J1.
