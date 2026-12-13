# Codes de sortie du helper

Spec §5.5, §5.8, §8.8. Type Rust : `glfos_core::entity::HelperExit`.

| Code | Variante | Sens | L'interface… |
|---|---|---|---|
| `0` | `Success` | tout est appliqué | affiche le succès ; propose de redémarrer si `reboot_required` |
| `1` | `Failed` | échec après le début des écritures (reconstruction en échec, glf-update `1` ou `2`), ou action d'un panneau en échec (`reason = "action_failed"`, y compris une action immédiate) ; fichiers restaurés | message d'échec, modifications gardées en attente |
| `2` | `Refused` | plan refusé avant toute écriture : forme, liste blanche, Nix invalide, action refusée, secret manquant, pré-évaluation en échec | message, renvoi au panneau si possible |
| `3` | `Conflict` | un fichier a changé depuis sa lecture ; rien n'est écrit | propose de recharger le panneau en gardant les modifications non conflictuelles |
| `4` | `ProtocolMismatch` | versions d'interface et de helper incompatibles | message clair (installation incohérente) |
| `5` | `Busy` | une autre application est en cours (verrou du helper) | « une application est déjà en cours » |
| `6` | `RetryNeeded` | glf-update a repris une installation interrompue (code `76`) | propose de relancer |
| `7` | `WaitTimeout` | glf-update toujours en cours après 2 h ; rien n'est écrit | message, modifications gardées |
| `8` | `RecoveryNeeded` | une application précédente a été interrompue | propose terminer ou restaurer (§5.8) |
| `10` | `Internal` | erreur interne du helper | dialogue d'erreur avec « Copier le rapport » |
| `64` | `Usage` | ligne de commande invalide | erreur interne de l'interface |

Le code `8` est renvoyé par `apply` et `immediate` tant que `journal.json` existe (`state.md`) ; `recover restore|finish` le lève. Un `recover finish` sur un journal resté à `writing` donne le code `2` (`reason = "recovery_needed"`) : il faut restaurer.

Codes que le helper **ne renvoie jamais** :

- `126`, `127` : réservés à `pkexec` (authentification annulée ou refusée) →
  l'interface revient silencieusement à l'état précédent ;
- `75`, `76` : codes de glf-update, traduits par le helper (attente et
  nouvelle tentative pour `75`, code `6` pour `76`) ;
- tout autre code (signal, plantage) : l'interface le traite comme une fin
  anormale (`ExecutionOutcome::Abnormal`) et lit `last-apply.json`.

Exemples : `examples/exit-codes-valid.json`, `examples/exit-codes-invalid.json`.
