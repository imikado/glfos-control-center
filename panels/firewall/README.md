# Panneau `firewall` — Pare-feu

Portage de nix-firewall-mngt 1.0.9 (spec §6.1). Toutes les fonctions de
l'ancienne application sont reprises (liste de parité : `docs/TEST_PARITY.md`,
annexe B, F1 à F14).

| | |
|---|---|
| Rôle | Pare-feu NixOS (`networking.firewall`) : interrupteur, règles de ports, presets, interfaces de confiance |
| Groupe | `network` (ordre 500) |
| Fonctionnalités (§4.8) | `rules` (interrupteur et règles), `presets` (catalogue par catégorie), `interfaces` (interfaces de confiance) |
| Fichiers gérés | `customConfig/GLF-Apps/firewall/settings.json`, `customConfig/GLF-Apps/firewall/firewall.nix` |
| Module généré | `networking.firewall.{enable, allowedTCPPorts, allowedUDPPorts, allowedTCPPortRanges, allowedUDPPortRanges, trustedInterfaces}` |
| Reconstruction | `switch` |
| Actions root | aucune (fichiers seulement, pipeline commun) |
| Migration « version 0 » | `customConfig/firewall.nix` (nix-firewall-mngt) : noms `# nfm:rule:` repris dans `settings.json`, ancien fichier et import `./firewall.nix` retirés |
| Mode `--demo` | règles variées (TCP, UDP, TCP+UDP, plage, ports multiples, règle désactivée, nom long, accents) et deux interfaces |

## Données

`settings.json` : une section par fonctionnalité.

```json
"settings": {
  "rules":      { "enable": true, "items": [ { "name": "SSH", "protocol": "tcp", "ports": { "single": 22 }, "enabled": true } ] },
  "presets":    { "applied": [ "ssh" ] },
  "interfaces": { "trusted": [ "docker0" ] }
}
```

`ports` vaut `{"single": 22}`, `{"range": [1714, 1764]}` ou `{"multiple": [80, 443]}`.
Le `.nix` généré est déterministe (ports triés et sans doublon). Une règle TCP+UDP
donne une entrée dans `allowedTCP*` et une dans `allowedUDP*` ; le nom, le
regroupement et les règles désactivées ne vivent que dans `settings.json`.

Les presets sont des données : `core/src/presets/catalog.json`. En ajouter un ne
touche que ce fichier.

## Lecture du Nix (`core/src/nix/reader.rs`)

Par l'arbre syntaxique (`glfos-nix`), jamais par expression régulière : notation
pointée ou imbriquée, commentaires, `enable` d'un autre service sans effet.

- `.nix` modifié à la main, `settings.json` présent : les changements reconnus
  sont repris (noms et règles désactivées gardés), signalés par une remarque
  (`health()`), et le `.nix` est régénéré à la prochaine application.
- `.nix` sans `settings.json`, ou ancien `customConfig/firewall.nix` : relecture,
  les règles sont reconstituées (voir ci-dessous).
- Tout ce qui n'est pas reconnu (attribut étranger, valeur calculée comme
  `lib.mkForce`, erreur de syntaxe) met le panneau en `Degraded` : rien n'est
  écrasé, jamais de liste vide. Les réglages libres vont dans `customConfig/default.nix`.

Reconstitution des règles : noms connus (commentaires `# nfm:` ou règles de
`settings.json`) d'abord, avec refusion TCP+UDP et ports multiples ; puis
reconnaissance des presets ; puis noms génériques (« TCP 8080 »).

## Différences avec l'ancienne application

Voulues (spec §6.1) : thème propre supprimé (`theme.conf` ignoré) ; noms en
données ; reconstruction par le pipeline commun (plus de terminal) ; doublons
refusés (même protocole et mêmes ports) ; règles désactivées conservées dans
`settings.json` (l'ancienne application les perdait au rechargement).

Corrections de bogues hérités (documentées dans `tests/corpus/README.md`) :
- `enable` lu sur l'attribut du pare-feu, pas sur le premier `enable` du fichier ;
- nom contenant `:` conservé ; règle à ports multiples ou TCP+UDP sur ports
  multiples refusionnée avec son nom ; plages TCP et UDP identiques sans
  commentaire reconnues comme preset TCP+UDP (« KDE Connect ») ;
- ports en double dans la liste Nix dédoublonnés (une règle, pas deux) ;
- ordre des règles lues : celui des commentaires `# nfm:` (l'ordre d'origine),
  puis presets reconnus, puis règles génériques ;
- un `firewall.nix` ancien contenant autre chose que `networking.firewall.*`
  n'est pas migré (`Degraded`, fichier laissé en place) au lieu d'être supprimé
  avec perte.

Traductions : les messages du domaine (`core`) sont des msgids anglais traduits
côté interface (`gettext(&message)`).

## Organisation

- `core/` (`glfos-panel-firewall`, sans GTK) : `src/lib.rs` assemble ;
  `src/{rules,presets,interfaces}/{domain,infrastructure}` ; `src/shared` (règle,
  protocole, ports) ; `src/files.rs` (lecture, données de démonstration) ;
  `src/nix/` (générateur, lecteur) ; `src/migration.rs`.
- `ui/` (`glfos-panel-firewall-ui`) : page d'accueil (`src/lib.rs`), pages
  `src/{rules,presets,interfaces}/`.
- `data/` : fragment `.desktop`.

## Validation des entrées qui finissent dans le Nix (sécurité)

NixOS insère les noms d'interface de confiance **sans guillemets** dans le
script iptables exécuté en root : seule une liste blanche est acceptée
(`interfaces::domain::validate_name`), à la saisie, à la relecture d'un
`firewall.nix` ou de `settings.json`, et dans la migration v0. Un nom invalide
dans un fichier existant met le panneau en `Degraded` (jamais d'écriture).

- 1 à 15 **octets**, caractères ASCII `[A-Za-z0-9_.+-]` uniquement ;
- ni `.` ni `..`, pas de `-` en tête (iptables le lirait comme une option) ;
- `+` accepté **seulement en dernière position** : c'est le joker d'iptables
  (`eth+` = toute interface commençant par `eth`) ; le `+` seul (toutes les
  interfaces) est refusé ;
- pas de `/`, d'espace, de `;`, backtick, `&`, `|`, `*`, `$`, quote, etc.

Les ports sont des entiers `u16` et les noms de règles ne vont jamais dans le
Nix (seulement `settings.json`) : aucune autre voie d'injection.

Lecture des fichiers : au-delà de 1 Mio, ou avec un octet NUL, le fichier est
refusé sans analyse (`Degraded`) ; le détail affiché est limité à 12 lignes et
1200 caractères, sans caractère de contrôle (`shared::excerpt`).
