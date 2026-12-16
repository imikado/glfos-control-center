# glfos-customized

Lecture et écriture de `/etc/nixos/customized.nix` et de
`/etc/nixos/glf-customizer-state.nix`, partagées par les panneaux
Personnalisation, Utilisateurs et À propos (spec §6.4). Formats **inchangés** :
les systèmes installés, glf-update et les retours arrière vers une génération
antérieure (donc vers glf-customizer) les relisent.

| Fichier | Contenu | Écrit par |
|---|---|---|
| `customized.nix`, région `glf-customizer managed` | profil, bureau, surcharges `glf.features.*`, réglages du mode avancé | Personnalisation |
| `customized.nix`, région `glf-customizer persistent` | nom de la machine (`networking.hostName`), comptes (`users.users.*`) | À propos, Utilisateurs |
| `glf-customizer-state.nix` | état durable `glf-customizer-state-v1` : mêmes données + applications inconnues d'un ancien GLF OS | les trois (clés disjointes, `StatePatch`) |

Marqueurs (conservés exactement, repris par `glfos_nix::regions`) :
`# >>> glf-customizer managed >>>` … `# <<< glf-customizer managed <<<` et
`# >>> glf-customizer persistent >>>` … `# <<< glf-customizer persistent <<<`.
Le texte hors des régions est gardé à l'octet près (`\r\n`, pas de fin de
ligne finale).

## Modules
- `catalog`, `advanced` : catalogues publiés par glf-os (lecture seule, tolérants).
- `accounts` : validations et modèle des comptes.
- `state` : lecture des régions et de l'état durable (`parse_customized`, `parse_state`, `render_state`), `StatePatch`.
- `writer` : contenu des régions (`managed_body`, `persistent_body`) et plan d'édition du fichier (`plan_managed`, `plan_persistent`).

## Conflits de régions et réglages ajoutés à la main
Deux bogues de glf-customizer (`tests/corpus/README.md`) sont corrigés :

1. **Fichier sans marqueurs** : glf-customizer le remplaçait en entier par son
   modèle. Ici la région gérée est **ajoutée** dans le module (avant son
   accolade fermante) et tout le reste est conservé.
2. **Région réécrite à côté de réglages ajoutés à la main** : la forme
   classique `config = lib.mkMerge [ … ];` n'est valable pour NixOS que si le
   module n'a pas d'autre réglage au premier niveau. `writer::analyze` lit le
   fichier hors des régions (arbre syntaxique) :
   - aucun autre attribut (ou seulement `imports`) : forme **classique**,
     identique à glf-customizer, chaque option gardée par `optionalAttrs` ;
   - d'autres attributs (`environment…`, `services…`) : forme **plate**
     (`glf.profile = …;`), sans garde `optionalAttrs` (un retour vers un GLF OS
     qui ne connaît pas une option échouerait) ; le panneau le signale ;
   - `config` défini hors de la région : écriture **refusée**
     (`EditError::ForeignConfig`), rien n'est écrit ;
   - `imports` défini hors des régions : la région persistante ne peut pas être
     écrite (`EditError::ForeignImports`, comme glf-customizer) ;
   - clé voulue par la région déjà définie hors des régions, en notation
     pointée ou imbriquée (`glf.profile = …;`, `glf = { profile = …; };`) :
     écriture **refusée** (`EditError::DuplicateSetting`, qui nomme la clé et
     demande de retirer la ligne à la main), jamais de doublon (BUG-TEST-13-001) ;
   - module sans en-tête de fonction (`{ … }` seul, `let … in { … }`) : l'en-tête
     `{ lib, … , ... }:` est ajouté, la région utilisant `lib.mkForce` (BUG-TEST-13-002) ;
   - fichier qui ne se lit pas (erreur de syntaxe, module qui n'est pas un
     attrset littéral) : écriture refusée, jamais « deviner ».

Région existante : `Edit::Region` (→ `FileOp::EditRegion`, se combine avec les
éditions des autres panneaux). `Edit::Whole` (→ `FileOp::Write`) seulement quand
le fichier est absent, qu'une région doit être créée ou retirée, ou que l'en-tête
doit gagner `options` / `lib`. Un `Write` complet ne se combine pas avec une autre
opération sur le même fichier ; il reste limité à ces cas rares (l'état durable passe par `EditKeys`).

## Écarts voulus avec glf-customizer
- Les sauts de ligne et l'absence de fin de ligne finale du texte hors région sont conservés (glf-customizer recomposait ligne par ligne).
- Fichier sans marqueurs et réglages à la main : voir ci-dessus.
- Les libellés des catalogues sont des msgids (`&str`) : la traduction (domaines `glf-catalog` et `glf-advanced`) est faite par l'interface.
