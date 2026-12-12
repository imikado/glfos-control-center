# Panneau `demo` — démonstration du contrat

Panneau **d'exemple**, sans équivalent dans les anciennes applications. Il
implémente tout le contrat de `glfos-panel-api` de la façon la plus simple
possible : il sert de modèle aux nouveaux panneaux, de cible de test au socle
(helper, pipeline, interface, suite de contrat) et ne doit pas être livré aux
utilisateurs (feature `demo` de `glfos-registry`, à retirer des features par
défaut dès que les vrais panneaux sont inscrits).

| | |
|---|---|
| Groupe | Système (ordre 1000, en fin de groupe) |
| Fonctionnalités (§4.8) | `message` : un interrupteur et un message |
| Fichiers gérés | `customConfig/GLF-Apps/demo/settings.json`, `customConfig/GLF-Apps/demo/demo.nix` |
| Module généré | `environment.etc."glfos-demo.txt".text = "<message>";` si activé, sinon `{ }` |
| Reconstruction | `switch` |
| Actions root | `write_marker` (après reconstruction, ou immédiate avec `"immediate": true`), `write_secret_digest` (secret `demo:pin`, n'écrit que l'empreinte SHA-256) dans `/var/lib/glfos-control-center/demo/` |
| Migration « version 0 » | ancien `customConfig/demo.nix` : suppression et retrait de `./demo.nix` dans `customConfig/default.nix` |
| Mode `--demo` | système vierge, aucun accès au système |

## Correspondance avec la spec

- Les six cas d'empreinte de §4.5 sont gérés dans `interpret()` (`core/src/lib.rs`) et testés dans `core/src/tests.rs`.
- Une erreur de lecture met le panneau en `Degraded` avec le chemin du fichier ; il refuse alors toute contribution (§4.3).
- Le format de `settings.json` et le générateur sont volontairement minimaux (`core/src/nix/`) : les vrais panneaux utilisent `glfos-nix` (IMPL-01).
