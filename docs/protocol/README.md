# Protocole interface ↔ helper — version 1

Contrat entre `glfos-control-center` (interface, utilisateur) et
`glfos-control-center-helper` (root, lancé par `pkexec`). Spec : §5.1 à §5.3,
§5.5, §5.6, §5.8, §8.1, §8.8. Types Rust de référence :

| Élément | Type | Crate |
|---|---|---|
| Version | `PROTOCOL_VERSION` (= 1) | `glfos_core::entity::protocol` |
| Requête (ligne 1 de stdin) | `ApplyRequest`, `HelperCommand`, `ApplyPlan`, `PanelPlan`, `FileOp`, `ExpectedFile`, `NixosPath` | `glfos_core::entity`, `glfos_panel_api` |
| Secrets (lignes suivantes) | `SecretRecord` → `SecretStore` | `glfos_core::entity::protocol`, `glfos_panel_api` |
| Encodage / décodage de stdin | `encode_helper_input`, `decode_helper_input` | `glfos_core::entity::protocol` |
| Événements (stdout) | `Event`, `LogStream`, `WaitReason`, `ResultStatus` | `glfos_panel_api` |
| Codes de sortie | `HelperExit` | `glfos_core::entity::protocol` |
| Limites | `PlanLimits::DEFAULT` | `glfos_core::entity` |

## Lancement

```
pkexec /chemin/absolu/glfos-control-center-helper apply [--dry-run]
pkexec /chemin/absolu/glfos-control-center-helper immediate [--dry-run]
glfos-control-center-helper --version
```

- `apply` : application différée (transaction, reconstruction, actions, §5.1) ;
- `immediate` : actions immédiates seules, sans fichier ni reconstruction (§5.6) ;
- `--dry-run` : tout sauf écrire et reconstruire ; ce qui serait fait est décrit par des événements `log` (§5.2).

Aucun autre argument : le plan, les secrets et toute valeur saisie passent par
l'entrée standard. Le chemin du helper est absolu et déclaré dans l'action
polkit unique `org.glfos.control-center.apply` (§5.2).

## Échange

```
interface                                         helper (root)
─────────                                         ─────────────
stdin  ─▶ ligne 1 : ApplyRequest (JSON, une ligne)       plan.md
          lignes 2… : un secret par ligne (JSON)         secrets.md
          EOF
stdout ◀─ événements JSON Lines, le dernier est `result`  events.md
code de sortie                                            exit-codes.md
```

1. Le helper lit toute l'entrée standard, **dans la limite** de
   `PlanLimits::DEFAULT` (ligne du plan ≤ 1 Mio, 64 secrets de 4 Kio au plus) ;
   au-delà, refus avant tout traitement (§5.8).
2. Il vérifie la version **avant** tout autre champ : une version différente
   donne le code `4` (`ProtocolMismatch`) avec un message clair (§8.8).
3. Il revalide tout (forme stricte, liste blanche, empreintes, actions par les
   handlers des panneaux, Nix analysé) : il ne fait pas confiance à
   l'interface (§5.2).
4. Il émet ses événements au fil de l'eau, termine par un événement `result`,
   et sort avec un code de `exit-codes.md`.

`pkexec` renvoie lui-même `126` ou `127` si l'authentification est annulée ou
refusée : l'interface revient alors à l'état précédent, sans message (§5.5).

## Compatibilité

- Tout objet JSON du protocole refuse les champs inconnus (`deny_unknown_fields`).
- Un changement incompatible incrémente `PROTOCOL_VERSION`. Un ajout de champ
  facultatif aussi, puisque l'autre côté le refuserait : interface et helper
  sont livrés dans le même paquet.

## Exemples

`examples/` contient pour chaque partie au moins un exemple valide et un
invalide. Ils sont vérifiés par les tests internes de
`crates/core/src/entity/protocol.rs` (le plan de `plan-valid.json` est
accepté, chaque `*-invalid*` est refusé pour la raison indiquée).

| Fichier | Contenu | Attendu |
|---|---|---|
| `plan-valid.json` | application du panneau `demo` : branchement, deux fichiers, deux actions, un secret déclaré | accepté (avec le secret `demo:pin`) |
| `plan-invalid-path.json` | chemin `../../etc/shadow` | refusé : chemin hors de `/etc/nixos` |
| `plan-invalid-field.json` | champ inconnu `run_as` | refusé : champ inconnu |
| `plan-invalid-protocol.json` | `"protocol": 2` | refusé : version (`4`) |
| `immediate-valid.json` | action immédiate `write_marker` | accepté |
| `immediate-invalid.json` | `immediate` avec fichier et `switch` | refusé : pas de fichier ni de reconstruction en immédiat |
| `stdin-valid.txt` | plan + secret | accepté |
| `stdin-invalid.txt` | secret non déclaré dans le plan | refusé |
| `events-valid.jsonl` | déroulé d'une application | chaque ligne accepté |
| `events-invalid.jsonl` | type inconnu, champ manquant ou inconnu, sentinelle texte | chaque ligne refusée |
| `exit-codes-valid.json` | codes du helper | tous connus |
| `exit-codes-invalid.json` | codes que le helper ne renvoie jamais (75, 76 de glf-update, 126, 127 de pkexec…) | aucun connu |
