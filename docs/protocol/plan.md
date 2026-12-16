# Requête et plan (ligne 1 de l'entrée standard)

Un objet JSON sur **une seule ligne**, terminé par `\n`. Exemple mis en forme :
`examples/plan-valid.json`.

## `ApplyRequest`

| Champ | Type | Obligatoire | Description |
|---|---|---|---|
| `protocol` | entier | oui | `1`. Lu en premier ; autre valeur → code `4` |
| `command` | `"apply"` \| `"immediate"` | oui | doit être la sous-commande de la ligne de commande |
| `plan` | `ApplyPlan` | oui | |

## `ApplyPlan`

| Champ | Type | Défaut | Description |
|---|---|---|---|
| `rebuild` | `"none"` \| `"switch"` \| `"boot"` | — (obligatoire) | le plus fort des contributions (`none < switch < boot`, §5.4) ; `switch` → `glf-update --apply-config --staged <dir> --switch`, `boot` → sans `--switch` |
| `wiring` | liste de `FileOp` | `[]` | opérations du socle : `customConfig/GLF-Apps/default.nix` et ligne `./GLF-Apps` de `customConfig/default.nix` (§4.6) |
| `panels` | liste de `PanelPlan` | `[]` | une entrée par panneau modifié, triées par identifiant |
| `secrets` | liste d'identifiants | `[]` | secrets qui suivent sur stdin : le helper exige **exactement** ceux-là |

Forme vérifiée (`ApplyPlan::check_shape`) : plan non vide, identifiants de
panneaux valides (`[a-z][a-z0-9-]*`) et uniques, secrets uniques, et les
limites de `PlanLimits::DEFAULT` : 64 panneaux, 512 opérations sur fichiers,
128 actions, 64 secrets.

En `immediate` : `rebuild` vaut `"none"` et aucune opération sur fichier
n'est permise (§5.6).

## `PanelPlan`

| Champ | Type | Défaut | Description |
|---|---|---|---|
| `panel` | texte | — | identifiant du panneau émetteur (`PanelDescriptor::id`) |
| `data_version` | entier | — | doit être celle du panneau compilé dans le helper (§8.8) |
| `files` | liste de `FileOp` | `[]` | contribution et migrations du panneau |
| `actions` | liste d'objets JSON | `[]` | actions root, forme propre au panneau ; chacune est confiée au `PrivilegedHandler` du panneau, qui refuse tout ce qu'il ne reconnaît pas. Un refus fait échouer **tout** le plan |

## `FileOp`

Objet étiqueté par `op`. `path` est relatif à `/etc/nixos` (`NixosPath` : pas
de `/` initial, pas de composant vide, `.` ou `..`, pas de `\` ni de caractère
de contrôle, 512 octets au plus). Le helper vérifie en plus sa **liste
blanche** (§5.2) : `customConfig/GLF-Apps/<id>/<fichier>` déclarés par
`managed_files`, `customConfig/GLF-Apps/default.nix`, `customized.nix`,
`glf-customizer-state.nix`, `flake.nix`, la seule ligne d'import dans
`customConfig/default.nix`, et pour la migration les `legacy_files` des
panneaux.

| `op` | Champs | Effet |
|---|---|---|
| `write` | `path`, `content`, `expected` | écriture complète, atomique |
| `delete` | `path`, `expected` | suppression (anciens fichiers migrés) |
| `edit_region` | `path`, `region`, `content`, `expected` | réécriture d'une région balisée, le reste du fichier conservé à l'octet près |
| `add_import` | `path`, `import`, `expected` | ajout idempotent d'un import (ex. `./GLF-Apps`) |
| `remove_import` | `path`, `import`, `expected` | retrait d'un import connu (migration) |
| `remove_block` | `path`, `block`, `expected` | retrait d'un bloc connu, ex. `fileSystems."/data"` (migration des disques) |
| `edit_keys` | `path`, `section`, `set`, `remove`, `expected` | modification de quelques clés de `glf-customizer-state.nix` seulement, le reste du fichier conservé (voir ci-dessous) |

`expected` : état du fichier **tel qu'il a été lu** par le panneau, `"absent"`
ou `{"sha256": "<64 chiffres hexadécimaux minuscules>"}`. Si un seul fichier
ne correspond plus, **rien n'est écrit**, code `3` (§5.8).

### `edit_keys` (REQ-IMPL-14-001)

Plusieurs panneaux (Personnalisation, Utilisateurs, À propos) modifient le même
`glf-customizer-state.nix` (format `glf-customizer-state-v1`, sans marqueurs).
Une écriture complète (`write`) ne peut pas être combinée avec une autre
opération sur le même fichier ; `edit_keys` le peut.

```json
{"op":"edit_keys","path":"glf-customizer-state.nix","section":"advanced",
 "set":{"hostname":"salon","mode":true},"remove":["groups.ana"],"expected":"absent"}
```

| Champ | Description |
|---|---|
| `path` | uniquement `glf-customizer-state.nix` (liste blanche) |
| `section` | `root` : clés `profile` et `desktop` (texte) ; `overrides` : clés `glf.features.*` (booléens) ; `advanced` : valeurs texte, sauf la clé `mode` (booléen) |
| `set` | objet clé → valeur (chaîne ou booléen JSON, selon la section) ; facultatif |
| `remove` | liste de clés retirées, appliquées **avant** `set` ; une clé absente est ignorée ; facultatif |

Règles :
- clés : 1 à 256 caractères parmi `A-Z a-z 0-9 . - _ :` ; textes sans caractère de contrôle ;
- toutes les opérations d'un même fichier portent le **même** `expected` (celui de la lecture) ; elles sont appliquées dans l'ordre du plan (panneaux triés par identifiant) ; deux panneaux qui visent des clés différentes ne s'écrasent donc pas ;
- fichier absent : état vide (`expected` vaut alors `"absent"`) ;
- format différent de `glf-customizer-state-v1`, section illisible ou valeur du mauvais type : plan refusé (code `2`), fichier inchangé ;
- seule la section visée est réécrite (rendu identique à celui de `glfos_customized::state::render_state`) ; le reste est recopié à l'identique ;
- une opération `edit_keys` ne peut pas être combinée avec `write` ou `delete` du même fichier.
