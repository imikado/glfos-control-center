# Événements (sortie standard du helper)

Spec §5.3. **JSON Lines** : un objet par ligne, étiqueté par `type`, champs
inconnus refusés. La sortie brute de glf-update / nixos-rebuild est relayée
en événements `log` ; les séquences ANSI sont retirées côté interface. Le
helper ignore `SIGPIPE` : une interface fermée n'interrompt jamais une
reconstruction (§5.8). Le journal complet part aussi dans journald
(`SYSLOG_IDENTIFIER=glfos-control-center`).

| `type` | Champs | Sens |
|---|---|---|
| `step` | `id`, `label` | début d'une étape ; `label` en anglais, l'interface traduit à partir de `id` |
| `log` | `stream` (`stdout` \| `stderr` \| `helper`), `line` | une ligne de journal, sans fin de ligne |
| `waiting` | `reason`, `since`?, `detail`? | le helper attend (§5.9) ; `since` en secondes Unix |
| `warning` | `code`, `message`, `panel`? | avertissement non bloquant |
| `result` | `status`, `reboot_required`, `reason`?, `message`? | **toujours le dernier** événement |

Les champs marqués `?` sont omis quand ils sont vides.

## Identifiants d'étape (`step.id`)

| `id` | Étape de §5.1 |
|---|---|
| `validate` | 7 : revalidation (forme, liste blanche, empreintes, actions, `--parse`) |
| `pre_evaluate` | 8 : pré-évaluation sur une copie temporaire de `/etc/nixos` |
| `wait_update` | 9 : attente d'un glf-update en cours |
| `write` | 10 : transaction du Control Center (sauvegardes, écritures, migrations) |
| `stage` | 11 : dossier préparé `/run/glf-customizer/apply-*` |
| `rebuild` | 12-13 : glf-update (ou repli nixos-rebuild) |
| `actions` | 14 : actions après reconstruction, ou actions immédiates |
| `restore` | restauration des fichiers du helper après un échec |

IMPL-03 peut ajouter des identifiants ; l'interface affiche `label` pour un
identifiant qu'elle ne connaît pas.

## `waiting.reason`

| Valeur | Sens |
|---|---|
| `glf_update_running` | un glf-update tient son verrou avant nos écritures : attente (2 h au plus), rien n'est écrit |
| `glf_update_retry` | glf-update a répondu `75` après nos écritures : fichiers gardés, attente puis nouvelle tentative |

## `warning.code`

| Valeur | Sens |
|---|---|
| `action_failed` | une action après reconstruction a échoué ; la configuration n'est pas annulée, l'action peut être relancée seule (§5.8) |
| `fallback_rebuild` | glf-update absent ou fichiers de glf-customizer absents : repli `nixos-rebuild` (§5.5) |
| `dry_run` | mode `--dry-run` : rien n'est écrit |

## `result`

| `status` | Sens | Codes de sortie associés |
|---|---|---|
| `success` | tout est appliqué (des `warning` ont pu précéder) | `0` |
| `failure` | échec après le début des écritures, fichiers restaurés | `1`, `6`, `10` |
| `refused` | refus avant toute écriture, rien n'a changé | `2`, `3`, `4`, `5`, `7`, `8`, `10` |

`reason` (codes stables) : `boot_mode` (redémarrage nécessaire), `invalid_plan`,
`not_allowed` (hors liste blanche), `action_refused`, `stale_file` (empreinte
périmée), `protocol_mismatch`, `busy`, `pre_evaluation_failed`,
`rebuild_failed`, `staging_refused` (glf-update code 2), `retry_needed`
(glf-update code 76), `wait_timeout`, `recovery_needed`, `internal_error`,
`not_implemented` (squelette), `action_failed` (voir ci-dessous).

### `reason = "action_failed"`

Une action d'un panneau a échoué dans une phase où l'échec est bloquant :

| Cas | `status` | Code | Fichiers |
|---|---|---|---|
| action **immédiate** (`immediate`, §5.6) | `failure` | `1` | rien n'est écrit |
| action **avant reconstruction** (`before_rebuild`) | `failure` | `1` | restaurés |

`message` contient le panneau et l'erreur de l'action. Une action **après
reconstruction** n'échoue jamais l'application : elle donne un événement
`warning` de code `action_failed` (champ `panel`), le `result` reste `success`
et la configuration est gardée ; l'action peut être relancée seule (§5.8).

Exemples : `examples/events-valid.jsonl`, `examples/events-invalid.jsonl`.
