# Fichiers d'état du helper

Spec §5.8. Le helper les écrit dans `/var/lib/glfos-control-center/` (dossier
`0700`, propriétaire root) ; l'interface les lit. Types Rust de référence :
`glfos_core::entity::{LastApply, WarningRecord, Journal, JournalFile,
JournalState, DirMode}` (`crates/core/src/entity/state.rs`). Tous refusent les
champs inconnus. Aucun ne contient de secret ni de contenu de fichier.

## `last-apply.json` (`0644`, écriture atomique)

Issue de la **dernière exécution** du helper, hors `--dry-run` (qui n'écrit
rien). Écrasé à chaque exécution ; **pas** écrasé quand le helper refuse de
démarrer parce qu'un autre tient son verrou (`busy`). L'interface le lit au
lancement suivant, notamment quand le helper s'est terminé de façon anormale
(signal, plantage, interface fermée).

| Champ | Type | Sens |
|---|---|---|
| `version` | entier | `1` |
| `command` | texte | `apply`, `immediate`, `recover restore`, `recover finish` |
| `finished` | entier | fin de l'exécution, secondes Unix (**pas** `finished_at`) |
| `status` | texte | `success`, `failure`, `refused` (comme `result.status`) |
| `reboot_required` | booléen | redémarrage nécessaire (mode `boot`) |
| `reason`? | texte | code stable de `result.reason` |
| `message`? | texte | message de `result` |
| `exit_code` | entier | code de sortie du helper (`exit-codes.md`) |
| `panels` | tableau de textes | identifiants des panneaux du plan |
| `warnings` | tableau | avertissements émis : `code`, `message`, `panel`? |

Les champs marqués `?` sont omis quand ils sont vides. Exemples :
`examples/last-apply-valid.json`, `examples/last-apply-invalid.json` (ancien
nom `finished_at`).

## `journal.json` (`0644`, écriture atomique)

Présent **tant qu'une application n'est pas validée** : créé après les
sauvegardes et avant les écritures, retiré au succès de la reconstruction ou
après restauration. Son existence au lancement suivant signale une application
interrompue : le helper refuse alors `apply` et `immediate` avec le code `8`
(`recovery_needed`) jusqu'à `recover restore` ou `recover finish`.

| Champ | Type | Sens |
|---|---|---|
| `version` | entier | `1` |
| `id` | texte | identifiant de l'application, aussi nom du dossier de sauvegarde |
| `state` | texte | `writing` (fichiers peut-être à moitié écrits) ou `written` |
| `started` | entier | début, secondes Unix |
| `rebuild` | texte | mode demandé : `switch`, `boot`, `none` |
| `fallback` | booléen | repli `nixos-rebuild` : les fichiers de glf-update sont dans la transaction |
| `panels` | tableau de textes | panneaux du plan |
| `system_before`? | chemin | génération active au début (`/run/current-system` résolu) |
| `backup_dir` | chemin | `/var/lib/glfos-control-center/backups/<id>` |
| `files` | tableau | `path` (relatif à `/etc/nixos`), `existed`, `mode`? (droits d'origine, entier), `backup`? (nom de la copie) |
| `created_dirs` | tableau de chemins | dossiers créés, du plus haut au plus profond (retirés à la restauration) |

Exemples : `examples/journal-valid.json`, `examples/journal-invalid.json`
(état inconnu).

## `backups/<id>/manifest.json` (`0600`)

Copie du journal au moment de la création (même format, `state: "writing"`) ;
elle accompagne les copies de fichiers (`0600`, dossier `0700`). Les
10 dernières sauvegardes sont gardées, les plus anciennes sont supprimées à la
validation d'une application.
