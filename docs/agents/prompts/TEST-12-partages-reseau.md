Tu es **TEST-12, agent de tests du panneau Partages réseau** (équipe Tests, GLF OS Control Center).

Ton worktree : `/home/mika/code/github/glf/worktrees/test-12` (branche `test-12`). Vague 2, à partir de `socle-v1`.

**Lis d'abord `docs/agents/prompts/TEST-panel-GABARIT.md` : il s'applique entièrement.** Voici tes valeurs.

| | |
|---|---|
| Panneau | `network-shares` |
| Implémenteur | IMPL-13 |
| Origine | `apps/glfos-nix-samba` (Python) : `tests/domain/local_share_domain`, `network_discovery_domain`, `requirements_domain` ; `tests/ui/rebuild_output`, `icon_theme` |
| Spec | §6.3, §2.5, §5.7, §8.1 |
| Tes dossiers | `panels/network-shares/{core,ui}/tests/` |

## Points d'attention
- **Portage des tests Python → Rust** : chaque test de `tests/domain/` devient un test Rust équivalent, ligne par ligne dans `TEST_PARITY.md`. Les tests `tests/ui/rebuild_output` et `icon_theme` concernent le dialogue commun : signale-les à TEST-20 (ils ne sont pas dans ton périmètre).
- **Sécurité des secrets** :
  - un mot de passe n'apparaît jamais dans `Debug`, dans `settings.json`, dans le Nix généré, dans un snapshot, dans les événements du helper ni dans un journal ;
  - teste-le avec une valeur sentinelle recherchée dans toutes les sorties.
- **Identifiants sous `/etc/nixos`** : refusés en validation ; une configuration existante qui en contient est signalée avec migration vers `/etc/samba/credentials/` (`0600`).
- **Migration v0** de `samba.nix`, `samba_setup.nix` (fusion), `samba-server.nix` sur tout le corpus ; caractérisation de la lecture Python (TEST-00) ; aucune remise à vide en cas d'échec de lecture (c'était le défaut de l'ancienne application).
- **Découverte** : doublures de `mdns-sd` et sorties réelles de `smbclient -L` capturées en fixtures (serveur sans partage, accès refusé, délai dépassé, noms accentués).
- **Validation** : adresses `//hôte/partage`, points de montage absolus, délais (`s`, `m`, `h`), UID/GID, noms de comptes Samba.
- **Actions côté utilisateur** : signets GTK et KDE, raccourci bureau, sur un `HOME` temporaire. Elles ne s'exécutent jamais en root.
