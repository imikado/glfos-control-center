# Panneau `customization` — Personnalisation

Reprend la partie « profil, applications, bureau, canal, mode avancé » de
`glf-customizer` (dépôt d'origine : `apps/glf-customizer`, Rust + GTK4). Le nom
de la machine et les comptes passent aux panneaux **À propos** et
**Utilisateurs** (décision provisoire 2 : trois panneaux).

| | |
|---|---|
| Groupe | `system` (ordre 100) |
| Fonctionnalités (§4.8) | `profile` (édition), `modules` (groupes et applications), `desktop` (GNOME / Plasma), `channel` (main / testing), `advanced` (mode avancé du catalogue `advanced.json`) |
| Fichiers gérés | **aucun dans `GLF-Apps/`** (`managed_files` vide). `/etc/nixos/customized.nix` (région `glf-customizer managed`), `/etc/nixos/glf-customizer-state.nix`, `/etc/nixos/flake.nix` (canal, inputs `glf.url` et `glf-channels.url`). Formats **inchangés** : voir `crates/customized/README.md` |
| Fichiers lus (lecture seule) | `/etc/glf/customizer/catalog.json` et `advanced.json` (source de vérité, publiés par glf-os), `configuration.nix` (édition et bureau choisis à l'installation), shells présents dans `/run/current-system/sw/bin` (bureau en place) |
| Reconstruction | `switch`, ou `boot` pour un changement de bureau, de canal ou d'une entrée `boot` du mode avancé |
| Actions root | aucune (pipeline commun, `glf-update --apply-config`) |
| Migration « version 0 » | sans objet : mêmes fichiers, mêmes formats. Les anciens formats (région « plate » 0.1, en-tête sans `options`, catalogue à libellés `{fr, en}`) sont relus ; ils sont mis à niveau à la prochaine écriture |
| Mode `--demo` | catalogues factices (profils, bureaux, 8 groupes dont sections, accents, nom long, mode avancé), système standard sous GNOME |
| Domaines gettext | `glf-catalog` et `glf-advanced` (libellés des catalogues, liés par la vue depuis `/etc/glf/customizer/{locale,advanced-locale}`) |

## Organisation
- `core/` (`glfos-panel-customization`, sans GTK) : `src/<fonctionnalité>/domain` (sans E/S), `src/shared` (interprétation des fichiers lus), `src/files.rs` (lecture par le port `FileSystem`, données `--demo`), `src/plan.rs` (du modèle aux `FileOp`).
- `ui/` : une page par fonctionnalité ; `health.rs` affiche `health()`.
- Écriture : crate `glfos-customized` (régions, état durable, plan d'édition).

## Écrit comment
- Région existante : `FileOp::EditRegion` (région `glf-customizer managed`) ; le reste du fichier est conservé à l'octet près.
- Fichier absent, région à créer, en-tête à compléter : `FileOp::Write` complet.
- État durable : `FileOp::EditKeys` (sections `Root`, `Overrides`, `Advanced`), seulement les clés de ce panneau ; celles du nom de machine et des comptes ne sont pas touchées. Fichier d'état absent : toutes les clés voulues. Se combine avec À propos et Utilisateurs dans une même application.
- Canal : `FileOp::Write` de `flake.nix` (`glfos_nix::flake::rewrite_channel`, schéma de flake vérifié).

## Écarts avec glf-customizer (voulus)
1. **Fichier sans marqueurs** : glf-customizer le remplaçait en entier ; ici la région gérée est ajoutée dans le module existant et le reste est gardé.
2. **Réglages ajoutés à la main hors de la région** : glf-customizer écrivait `config = lib.mkMerge [ … ]` à côté de `environment…` ou `services…`, un module que NixOS refuse. Ici la région est écrite à plat (`glf.profile = …;`, sans garde `optionalAttrs`, signalé par une remarque) ; si le fichier définit lui-même `config`, ou ne se lit pas, l'écriture est refusée (bloquant dans la validation) et rien n'est écrit.
3. Le texte hors région garde ses fins de ligne `\r\n` et l'absence de fin de ligne finale.
4. Nom de la machine et comptes : panneaux À propos et Utilisateurs. Ce panneau garde leurs clés dans l'état durable.
5. Pas de bouton Appliquer propre : les modifications rejoignent les modifications en attente de la fenêtre (§3.3). Un panneau sans catalogue (système sans le module GLF OS) est masqué (`Hidden`).
6. Le canal n'est modifiable que sur un flake de schéma connu, et seulement si `glf.url` pointe sur `main` ou `testing` (comme avant).
7. Le fichier `glf-customizer-state.nix` est partagé avec À propos et Utilisateurs : chacun n'émet que ses clés (`EditKeys`), plusieurs panneaux s'appliquent dans le même plan (REQ-IMPL-14-001, BUG-QA-01-007).

## Reste à valider sur le vrai système
Voir `status/IMPL-14.md` (parcours Appliquer réel, changement de bureau et de canal, rendu des listes).
