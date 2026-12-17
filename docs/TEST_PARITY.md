# Parité des tests des anciennes applications

Ce document suit la reprise de **chaque** test des cinq anciennes applications
dans le Control Center (spec §8.2, « Reprise des tests existants » ; §10,
conditions communes). Il est vérifié en revue à chaque jalon : aucune fonction
d'une ancienne application n'est retirée tant que son test équivalent n'est
pas vert ici.

- **Rédacteur unique** : TEST-00. Les agents TEST demandent un changement
  d'état par `requests/REQ-<ID>-…` adressée à TEST-00, ou TEST-00 le relève
  dans leur statut (`status/<ID>.md`).
- **États** : `à porter` ; `porté : <chemin du test>` ; `manquant` (test à écrire, voir la requête ouverte) ; `obsolète : <raison>`. Un test n'est « porté » que si son équivalent a été retrouvé dans le code du dépôt (relevé du 2026-12-17, `main` = `4b1ca49`, qa-ready-7).
- **Destinations** (spec §4.2, §4.8) : `panels/<id>/core/tests/` pour le
  domaine d'un panneau, `crates/<crate>/tests/` pour le socle. Le nom exact du
  fichier est laissé à l'agent TEST responsable.
- Sources (lecture seule) : `/home/mika/code/github/glf/apps/<application>`,
  versions et commits relevés dans `tests/corpus/expected/legacy/*/_meta.json`
  (glf-customizer 0.3.1 `c49daa8`, glfos-nix-samba 1.4.0 `1b93d80`, glf-scx 0.1.0 `7376207`, nix-disk 2.3.5 `8a5b400`,
  nix-firewall-mngt 1.0.9 `d589f97`).

## Synthèse

| Application | Tests existants | Portés | Manquants | Obsolètes | Agents |
|---|---|---|---|---|---|
| glf-customizer | 110 (105 `#[test]` dans `src/`, 5 dans `tests/apply_dry_run.rs`) | 108 | 2 | 0 | TEST-13, TEST-02 |
| glfos-nix-samba | 31 méthodes `unittest` (`tests/domain/`) + 2 scripts (`tests/ui/`) | 28 | 0 | 5 | TEST-12, TEST-02, TEST-20 |
| glf-scx | 3 | 3 | 0 | 0 | TEST-10 |
| nix-disk | 1 | 1 | 0 | 0 | TEST-11 |
| nix-firewall-mngt | 0 (remplacés par la caractérisation, annexe A) | — | — | — | TEST-10 |
| **Total** | **147** | **140** | **2** | **5** | |

Annexe A : 13 familles de résultats de caractérisation, toutes portées. Annexe B (58 lignes) : 40 portées, 12 partielles (cœur testé, interface non testée : aucun `panels/*/ui/tests/` n'existe encore), 3 sans objet (changements voulus F14, D8, D12), 3 sans test (D1 et C10 à trancher, S14 interface).

**Manquants (2) par agent responsable**

| Agent | Test manquant | Requête |
|---|---|---|
| TEST-02 | `domain/accounts.rs::secret_is_read_without_reallocation` (le `Secret` de `panel-api` efface sa mémoire par `zeroize`, aucun test n'en vérifie l'effet) | `REQ-TEST-00-002` |
| TEST-13 | `infrastructure/state.rs::misunderstood_block_is_preserved_verbatim` (bloc `advanced` non compris recopié tel quel par `crates/customized`) | `REQ-TEST-00-003` |

Remarques : plusieurs « portés » le sont par un test d'une autre nature que l'original (`apply.rs` et `accounts.rs` d'infrastructure sont devenus des actions typées du helper) ; trois lignes de `state.rs` (bureau en place, édition, préfixe de clé) s'appuient sur un test interne unique d'IMPL-14 (`crates/customized/src/state.rs::configuration_values_and_desktop_detection`) et une sur un test interne d'IMPL-02 (`crates/helper/src/host.rs::private_dir_and_modes`).

## glf-customizer

### `src/application/state.rs` (15)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `application/state.rs::profile_app_defaults_are_applied` | Les applications prennent la valeur par défaut que leur donne le profil choisi | `panels/customization/core/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::profile_app_defaults_are_applied` |
| `application/state.rs::active_group_apps_are_written_explicitly` | Les applications d'un groupe actif sont écrites explicitement dans les surcharges | `panels/customization/core/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::active_group_apps_are_written_explicitly` |
| `application/state.rs::saved_selections_survive_catalog_default_changes` | Un choix enregistré survit à un changement de valeur par défaut du catalogue | `panels/customization/core/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::saved_selections_survive_catalog_default_changes` |
| `application/state.rs::old_persisted_app_override_keeps_priority` | Une ancienne surcharge d'application enregistrée garde la priorité sur le profil | `panels/customization/core/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::old_persisted_app_override_keeps_priority_over_the_profile` |
| `application/state.rs::advanced_state_is_ignored_without_catalog` | Sans catalogue avancé, l'état avancé est ignoré (mode invisible) | `panels/customization/core/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::advanced_state_is_ignored_without_catalog` |
| `application/state.rs::advanced_state_keeps_only_valid_choices` | Seuls les choix avancés présents dans le catalogue sont gardés | `panels/customization/core/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::advanced_state_keeps_only_valid_choices` |
| `application/state.rs::unchecking_puts_choices_asleep_or_forgets_an_untouched_mode` | Décocher le mode avancé met les choix en sommeil, ou oublie un mode jamais touché | `panels/customization/core/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::unchecking_puts_choices_asleep_or_forgets_an_untouched_mode` |
| `application/state.rs::a_restart_keeps_the_personal_folder_of_a_deleted_account` | Après redémarrage de l'interface, la décision de garder le dossier personnel d'un compte supprimé est conservée | `panels/users/core/tests/` | TEST-13 | porté : `panels/users/core/tests/parity.rs::the_personal_folder_decision_travels_in_the_root_action` |
| `application/state.rs::nothing_is_sent_while_the_mode_was_never_known` | Aucun argument avancé n'est envoyé tant que le mode n'a jamais été connu | `panels/customization/core/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::nothing_advanced_is_written_while_the_mode_was_never_known` |
| `application/state.rs::hostname_is_validated_live_and_kept_when_unchecked` | Le nom de machine est validé à la saisie et gardé quand le mode avancé est décoché | `panels/about/core/tests/` | TEST-13 | porté : `panels/about/core/tests/parity.rs::the_hostname_is_validated_live_with_the_catalog_pattern`, `panels/about/core/tests/parity.rs::the_hostname_is_kept_when_the_advanced_mode_is_unchecked` |
| `application/state.rs::rows_groups_and_deletion_rules` | Lignes de comptes, groupes proposés et règles de suppression (compte courant, admin) | `panels/users/core/tests/` | TEST-13 | porté : `panels/users/core/tests/parity.rs::rows_groups_and_deletion_rules` |
| `application/state.rs::created_and_deleted_accounts_reach_argv_and_stdin` | Comptes créés/supprimés : noms en arguments, mots de passe sur l'entrée standard seulement | `panels/users/core/tests/` | TEST-13 | porté : `panels/users/core/tests/parity.rs::the_password_is_nowhere_but_in_the_secret`, `panels/users/core/tests/privileged.rs::the_password_goes_through_stdin_only_and_the_hash_file_is_private` |
| `application/state.rs::groups_no_longer_offered_are_not_sent` | Un groupe qui n'est plus proposé par le catalogue n'est pas envoyé | `panels/users/core/tests/` | TEST-13 | porté : `panels/users/core/tests/parity.rs::groups_outside_the_catalog_are_refused_at_the_source` |
| `application/state.rs::accounts_outside_the_configuration_are_locked` | Les comptes non déclarés dans la configuration sont verrouillés (non modifiables) | `panels/users/core/tests/` | TEST-13 | porté : `panels/users/core/tests/parity.rs::accounts_outside_the_configuration_are_locked` |
| `application/state.rs::pending_creation_can_be_cancelled` | Une création de compte en attente peut être annulée | `panels/users/core/tests/` | TEST-13 | porté : `panels/users/core/tests/parity.rs::a_pending_creation_can_be_cancelled` |

### `src/domain/accounts.rs` (8)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `panels/users/core/tests/parity.rs::a_pending_creation_can_be_cancelled` |
|---|---|---|---|---|
| `domain/accounts.rs::names_follow_the_contract_patterns` | Noms de comptes et de groupes conformes au motif du contrat ; noms réservés refusés | `panels/users/core/tests/` | TEST-13 | porté : `crates/customized/tests/accounts.rs::names_follow_the_contract_patterns` |
| `domain/accounts.rs::hostname_matches_the_published_pattern` | Nom de machine conforme au motif publié par le catalogue | `panels/about/core/tests/` | TEST-13 | porté : `crates/customized/tests/accounts.rs::hostname_matches_the_published_pattern` |
| `domain/accounts.rs::description_and_password_rules` | Règles de description (caractères) et de mot de passe (longueur, caractères interdits) | `panels/users/core/tests/` | TEST-13 | porté : `crates/customized/tests/accounts.rs::description_rules`, `panels/users/core/tests/parity.rs::password_rules_are_refused_without_echoing_the_value` |
| `domain/accounts.rs::secret_never_shows_its_bytes` | Un secret n'apparaît jamais dans `Debug`/`Display` | `crates/helper/tests/` (type secret du protocole) | TEST-02 | porté : `crates/panel-api/tests/contract.rs::secrets_never_appear_in_debug_output` |
| `domain/accounts.rs::secret_is_read_without_reallocation` | Lecture d'un secret sans réallocation (aucune copie laissée en mémoire) | `crates/helper/tests/` | TEST-02 | **manquant** (le type `Secret` efface sa mémoire par `zeroize`, aucun test ne vérifie l'absence de copie) |
| `domain/accounts.rs::admin_comes_first_in_extra_groups` | `wheel` est placé en tête de `extraGroups` pour un administrateur | `panels/users/core/tests/` | TEST-13 | porté : `crates/customized/tests/accounts.rs::admin_comes_first_in_extra_groups` |
| `domain/accounts.rs::durable_values_round_trip_through_merge` | Les valeurs durables des comptes font l'aller-retour par la fusion | `panels/users/core/tests/` | TEST-13 | porté : `crates/customized/tests/accounts.rs::durable_values_round_trip_through_merge` |
| `domain/accounts.rs::merge_keeps_only_accounts_tracked_and_declared` | La fusion ne garde que les comptes suivis et déclarés | `panels/users/core/tests/` | TEST-13 | porté : `crates/customized/tests/accounts.rs::merge_keeps_only_accounts_tracked_and_declared` |

### `src/domain/advanced.rs` (11)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/customized/tests/accounts.rs::merge_keeps_only_accounts_tracked_and_declared` |
|---|---|---|---|---|
| `domain/advanced.rs::contract_catalog_is_read_in_order` | Le catalogue `advanced.json` est lu dans l'ordre déclaré | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::contract_catalog_is_read_in_order` |
| `domain/advanced.rs::contract_persistent_entries_are_read` | Les entrées `persistent` sont reconnues | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::contract_persistent_entries_are_read` |
| `domain/advanced.rs::invalid_persistent_entries_are_ignored` | Une entrée persistante invalide est ignorée | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::invalid_and_unknown_entries_are_ignored_with_a_reason` |
| `domain/advanced.rs::persistent_entries_are_written_whatever_the_checkbox` | Les entrées persistantes sont écrites que le mode soit coché ou non | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::persistent_entries_are_written_whatever_the_checkbox` |
| `domain/advanced.rs::startup_animation_stays_written_and_requires_a_restart` | L'animation de démarrage reste écrite et demande un redémarrage (`boot`) | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::startup_animation_stays_written_and_requires_a_restart` |
| `domain/advanced.rs::boot_text_entry_requires_a_restart_when_it_changes` | Une entrée texte d'activation `boot` demande un redémarrage seulement si elle change | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::boot_text_entry_requires_a_restart_only_when_the_catalog_says_so` |
| `domain/advanced.rs::invalid_catalog_hides_the_mode` | Un catalogue avancé invalide masque le mode avancé | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::invalid_catalog_hides_the_mode` |
| `domain/advanced.rs::unknown_or_invalid_entries_are_ignored` | Entrées inconnues ou invalides ignorées (catalogue plus récent) | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::invalid_and_unknown_entries_are_ignored_with_a_reason` |
| `domain/advanced.rs::region_assignments_follow_the_checkbox` | Les affectations écrites dans la région suivent la case du mode avancé | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::region_assignments_follow_the_checkbox` |
| `domain/advanced.rs::writer_never_receives_a_value_outside_the_choices` | L'écrivain ne reçoit jamais une valeur hors des choix du catalogue | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::writer_never_receives_a_value_outside_the_choices` |
| `domain/advanced.rs::boot_is_required_only_by_a_changed_boot_entry` | Seule une entrée `boot` modifiée impose le mode `boot` | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::boot_is_required_only_by_a_changed_boot_entry` |

### `src/domain/catalog.rs` (5)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/customized/tests/catalogs.rs::boot_is_required_only_by_a_changed_boot_entry` |
|---|---|---|---|---|
| `domain/catalog.rs::old_catalog_defaults_apps_to_enabled` | Ancien catalogue sans valeur par défaut : applications activées | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::old_catalog_defaults_apps_to_enabled` |
| `domain/catalog.rs::profile_override_wins_over_app_default` | La valeur du profil l'emporte sur la valeur par défaut de l'application | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::profile_override_wins_over_app_default_in_the_real_catalog` |
| `domain/catalog.rs::unknown_future_catalog_fields_are_ignored` | Les champs inconnus d'un catalogue futur sont ignorés | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::unknown_future_catalog_fields_are_ignored` |
| `domain/catalog.rs::apps_by_section_keeps_declared_order_and_unsectioned_first` | Applications groupées par sous-section, ordre déclaré, non classées en premier | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::apps_by_section_keeps_declared_order_and_unsectioned_first_in_the_real_catalog` |
| `domain/catalog.rs::legacy_catalog_without_sections_still_parses` | Un catalogue sans sous-sections est toujours lu | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::legacy_catalog_without_sections_still_parses` |

### `src/infrastructure/accounts.rs` (14)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/customized/tests/catalogs.rs::legacy_catalog_without_sections_still_parses` |
|---|---|---|---|---|
| `infrastructure/accounts.rs::argv_follows_the_contract_without_any_password` | Les arguments des actions de comptes suivent le contrat, sans aucun mot de passe | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::the_password_goes_through_stdin_only_and_the_hash_file_is_private` (argv sans mot de passe), `crates/system/tests/executor.rs::plan_and_secrets_go_through_stdin_never_argv` |
| `infrastructure/accounts.rs::stdin_payload_carries_the_passwords` | Les mots de passe passent sur l'entrée standard (`<compte>\0<mot de passe>\0`) | `crates/helper/tests/` | TEST-02 | porté : `crates/system/tests/executor.rs::plan_and_secrets_go_through_stdin_never_argv`, `crates/helper/tests/security.rs::secrets_must_match_the_plan_exactly` |
| `infrastructure/accounts.rs::malformed_stdin_is_refused_without_echoing_it` | Une entrée standard malformée est refusée sans être recopiée dans les messages | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::malformed_actions_are_refused`, `crates/helper/tests/security.rs::malformed_json_is_refused` |
| `infrastructure/accounts.rs::plan_creates_keeps_and_deletes` | Le plan de comptes crée, garde et supprime selon la demande | `panels/users/core/tests/` | TEST-13 | porté : `panels/users/core/tests/parity.rs::the_plan_creates_keeps_and_deletes` |
| `infrastructure/accounts.rs::plan_refuses_everything_outside_the_contract` | Le plan refuse tout ce qui sort du contrat (root, compte système, groupe hors liste) | `panels/users/core/tests/` | TEST-13 | porté : `panels/users/core/tests/parity.rs::the_plan_refuses_everything_outside_the_contract` |
| `infrastructure/accounts.rs::untracked_and_undeclared_accounts_are_left_alone` | Les comptes non suivis ou non déclarés ne sont jamais modifiés | `panels/users/core/tests/` | TEST-13 | porté : `panels/users/core/tests/parity.rs::untracked_accounts_are_copied_as_they_are` |
| `infrastructure/accounts.rs::mkpasswd_gets_the_password_on_stdin_only` | `mkpasswd` reçoit le mot de passe sur l'entrée standard seulement, environnement vide | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::the_password_goes_through_stdin_only_and_the_hash_file_is_private` |
| `infrastructure/accounts.rs::hash_files_are_private_and_replace_links` | Les empreintes sont écrites en `0600` et remplacent un lien symbolique au lieu de le suivre | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::the_password_goes_through_stdin_only_and_the_hash_file_is_private` (0600), `crates/helper/tests/root_system.rs::symlinks_are_never_followed` |
| `infrastructure/accounts.rs::only_deleted_human_uids_may_be_stopped` | Seuls les processus d'un UID humain supprimé peuvent être arrêtés | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::a_forged_marker_cannot_make_the_helper_touch_a_system_uid` |
| `infrastructure/accounts.rs::processes_are_selected_by_real_uid_only` | Les processus sont choisis par UID réel uniquement | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::processes_are_chosen_by_real_uid_of_the_deleted_account_only` |
| `infrastructure/accounts.rs::session_mounts_are_chosen_by_type_and_strict_prefix` | Les montages de session sont choisis par type et préfixe strict | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::session_mounts_are_chosen_by_type_and_strict_prefix` |
| `infrastructure/accounts.rs::cleanup_commands_are_exact_and_never_run_here` | Les commandes de nettoyage sont exactes et jamais exécutées par le test | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::dry_run_writes_and_runs_nothing`, `panels/users/core/tests/privileged.rs::finish_removes_the_hash_and_the_folder_only_when_every_guard_holds` |
| `infrastructure/accounts.rs::mounts_below_a_home_are_found` | Les montages sous un dossier personnel sont détectés | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::a_real_mount_below_the_home_keeps_the_folder` |
| `infrastructure/accounts.rs::home_is_deleted_only_when_every_guard_holds` | Le dossier personnel n'est supprimé que si toutes les gardes tiennent | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::finish_removes_the_hash_and_the_folder_only_when_every_guard_holds` |

### `src/infrastructure/apply.rs` (17)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `panels/users/core/tests/privileged.rs::finish_removes_the_hash_and_the_folder_only_when_every_guard_holds` |
|---|---|---|---|---|
| `infrastructure/apply.rs::capabilities_are_decoded` | Les capacités annoncées par `glf-update --capabilities` sont décodées | `crates/core/tests/` (pipeline, §5.5) | TEST-02 | porté : `crates/helper/tests/pipeline.rs::fallback_when_glf_update_lacks_apply_config` |
| `infrastructure/apply.rs::exit_codes_map_to_messages` | Chaque code de sortie de glf-update donne son message | `crates/core/tests/` (pipeline) | TEST-02 | porté : `crates/helper/tests/pipeline.rs::code_1_restores_our_files`, `crates/helper/tests/pipeline.rs::code_76_asks_to_retry`, `crates/helper/tests/pipeline.rs::other_codes_crash_and_cut_output` |
| `infrastructure/apply.rs::boot_only_when_desktop_channel_or_boot_entry_changes` | Mode `boot` seulement si bureau, canal ou entrée `boot` change, sinon `switch` | `crates/core/tests/` (règle de mode, §5.4) | TEST-02 | porté : `panels/customization/core/tests/parity.rs::boot_entry_changes_need_a_boot_rebuild_and_switch_entries_do_not`, `crates/customized/tests/catalogs.rs::boot_is_required_only_by_a_changed_boot_entry` |
| `infrastructure/apply.rs::glf_update_arguments_follow_the_action` | Arguments de `glf-update --apply-config --staged <dir> [--switch]` selon l'action | `crates/helper/tests/` | TEST-02 | porté : `crates/helper/tests/pipeline.rs::code_0_commits_the_transaction_and_runs_after_rebuild_actions` (appel journalisé du faux glf-update), `crates/helper/tests/pipeline.rs::boot_mode_reports_reboot_required` |
| `infrastructure/apply.rs::channel_rewrite_is_computed_in_memory` | Réécriture idempotente des URL `glf.url`/`glf-channels.url` du flake, en mémoire | `crates/nix/tests/` (flake, §4.5) | TEST-02 | porté : `crates/nix/tests/corpus.rs::flakes_of_the_corpus` |
| `infrastructure/apply.rs::rebuild_target_reads_the_configuration_name` | Lecture du nom `nixosConfigurations.<nom>` du flake (avec guillemets) | `crates/nix/tests/` (attribut flake, §4.5) | TEST-02 | porté : `crates/nix/tests/corpus.rs::flakes_of_the_corpus` |
| `infrastructure/apply.rs::only_default_paths_go_through_glf_update` | Seuls les chemins par défaut passent par glf-update ; chemins surchargés = écriture directe | `crates/helper/tests/` | TEST-02 | porté : `crates/helper/tests/binary.rs::production_binary_ignores_the_sandbox_variables` |
| `infrastructure/apply.rs::staging_matches_direct_write` | Le dossier préparé contient exactement ce que l'écriture directe produirait | `crates/helper/tests/` | TEST-02 | porté : `crates/helper/tests/pipeline.rs::staged_directory_passes_the_real_glf_update_checks` |
| `infrastructure/apply.rs::staging_directory_is_private` | Dossier préparé `/run/glf-customizer/apply-*` en `0700`, fichiers privés | `crates/helper/tests/` | TEST-02 | porté : `crates/helper/src/host.rs::private_dir_and_modes` (test interne IMPL-02) |
| `infrastructure/apply.rs::argv_is_unchanged_while_the_mode_was_never_known` | Arguments inchangés tant que le mode avancé n'a jamais été connu (compatibilité) | `panels/customization/core/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::nothing_advanced_is_written_while_the_mode_was_never_known` |
| `infrastructure/apply.rs::advanced_arguments_reach_the_privileged_side` | Les choix avancés arrivent côté privilégié | `crates/helper/tests/` (actions du panneau Personnalisation) | TEST-02 | porté : `panels/customization/core/tests/parity.rs::region_assignments_follow_the_checkbox` |
| `infrastructure/apply.rs::malformed_advanced_arguments_are_refused` | Arguments avancés malformés refusés | `crates/helper/tests/` | TEST-02 | porté : `crates/customized/tests/catalogs.rs::text_entry_is_validated_with_the_catalog_pattern` |
| `infrastructure/apply.rs::root_refuses_advanced_choices_outside_the_catalog` | Le côté root refuse un choix avancé hors catalogue | `crates/helper/tests/` | TEST-02 | porté : `panels/customization/core/tests/parity.rs::a_value_outside_the_choices_is_refused` |
| `infrastructure/apply.rs::persistent_arguments_are_parsed_and_checked` | Nom de machine et comptes : arguments lus et vérifiés côté root | `crates/helper/tests/` | TEST-02 | porté : `panels/about/core/tests/parity.rs::the_hostname_is_validated_live_with_the_catalog_pattern`, `panels/users/core/tests/privileged.rs::hostile_names_are_refused_by_every_action` |
| `infrastructure/apply.rs::hostname_and_accounts_apply_with_switch` | Nom de machine et comptes s'appliquent en `switch` | `crates/core/tests/` (règle de mode) | TEST-02 | porté : `panels/about/core/tests/parity.rs::a_new_name_is_written_with_mkforce_in_the_persistent_region_only` (mode Switch) |
| `infrastructure/apply.rs::pkexec_gets_no_password_in_argv_or_environment` | Aucun mot de passe dans les arguments ni l'environnement de pkexec | `crates/helper/tests/` | TEST-02 | porté : `crates/system/tests/executor.rs::plan_and_secrets_go_through_stdin_never_argv`, `crates/system/tests/executor.rs::clear_env_mode_keeps_only_sandbox_variables` |
| `infrastructure/apply.rs::passwords_reach_the_child_on_stdin_only` | Les mots de passe n'atteignent le processus enfant que par l'entrée standard | `crates/helper/tests/` | TEST-02 | porté : `crates/system/tests/executor.rs::plan_and_secrets_go_through_stdin_never_argv`, `crates/helper/tests/security.rs::secret_never_appears_in_events_files_or_last_apply` |

### `src/infrastructure/catalog_reader.rs` (1)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/system/tests/executor.rs::plan_and_secrets_go_through_stdin_never_argv`, `crates/helper/tests/security.rs::secret_never_appears_in_events_files_or_last_apply` |
|---|---|---|---|---|
| `infrastructure/catalog_reader.rs::missing_or_unreadable_advanced_catalog_hides_the_mode` | Catalogue avancé absent ou illisible : mode avancé masqué, sans erreur bloquante | `panels/customization/core/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::invalid_catalog_hides_the_mode`, `panels/customization/core/tests/behaviour.rs::a_broken_advanced_catalog_only_hides_the_advanced_mode` |

### `src/infrastructure/nix_writer.rs` (17)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/customized/tests/catalogs.rs::invalid_catalog_hides_the_mode`, `panels/customization/core/tests/behaviour.rs::a_broken_advanced_catalog_only_hides_the_advanced_mode` |
|---|---|---|---|---|
| `infrastructure/nix_writer.rs::generated_options_are_guarded_for_older_glf_os` | Chaque option écrite est gardée par `lib.optionalAttrs (lib.hasAttrByPath … options)` (retour arrière) | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/snapshots.rs::fresh_install_standard` (instantané : gardes `hasAttrByPath`) |
| `infrastructure/nix_writer.rs::existing_old_template_gets_options_argument` | Un ancien en-tête reçoit l'argument `options` sans toucher au reste | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/legacy_bugs.rs::a_plain_attrset_module_gains_the_arguments_the_region_needs` |
| `infrastructure/nix_writer.rs::generated_region_remains_readable_by_state_parser` | La région écrite est relue à l'identique | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_apply.rs::rewriting_without_change_is_a_fixed_point` |
| `infrastructure/nix_writer.rs::region_never_known_is_identical_to_fc7d91f` | Sans mode avancé jamais connu, la région est identique octet pour octet à fc7d91f | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_apply.rs::successful_scenarios_write_the_same_bytes_as_glf_customizer` |
| `infrastructure/nix_writer.rs::region_checked_writes_the_gate_then_the_values` | Mode coché : la porte `glf.advanced.enable` puis les valeurs | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/catalogs.rs::region_assignments_follow_the_checkbox` |
| `infrastructure/nix_writer.rs::region_unchecked_keeps_the_choices_asleep` | Mode décoché : choix gardés en sommeil (non écrits comme actifs) | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/snapshots.rs::advanced_mode_on_and_off`, `panels/customization/core/tests/parity.rs::unchecking_puts_choices_asleep_or_forgets_an_untouched_mode` |
| `infrastructure/nix_writer.rs::written_advanced_lines_are_read_back` | Les lignes avancées écrites sont relues | `crates/customized/tests/` | TEST-13 | porté : `panels/customization/core/tests/behaviour.rs::applied_changes_are_read_back_and_the_second_application_is_empty` |
| `infrastructure/nix_writer.rs::contract_lines_are_written_in_the_second_region` | Nom de machine et comptes vont dans la région `persistent` | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/snapshots.rs::persistent_region_with_hostname_and_accounts`, `panels/about/core/tests/parity.rs::a_new_name_is_written_with_mkforce_in_the_persistent_region_only` |
| `infrastructure/nix_writer.rs::produced_files_have_a_balanced_nix_shape` | Fichiers produits bien formés (accolades et crochets équilibrés) | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/properties.rs::managed_region_always_gives_valid_nix_and_keeps_the_rest` |
| `infrastructure/nix_writer.rs::old_customizers_keep_the_second_region_byte_for_byte` | Un ancien Customizer recopie la seconde région octet pour octet | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/properties.rs::persistent_rewrite_keeps_the_managed_region_bytes`, `crates/customized/tests/parity_apply.rs::successful_scenarios_write_the_same_bytes_as_glf_customizer` |
| `infrastructure/nix_writer.rs::second_region_is_dropped_when_nothing_persists` | La seconde région est retirée quand rien n'est persistant | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/legacy_bugs.rs::crlf_and_missing_final_newline_are_kept_outside_the_regions` (ajout et retrait de la région persistante) |
| `infrastructure/nix_writer.rs::user_content_stays_and_the_region_returns_after_the_managed_one` | Le contenu de l'utilisateur reste ; la seconde région revient après la région gérée | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/properties.rs::managed_and_persistent_regions_merge_in_any_order`, `crates/customized/tests/snapshots.rs::existing_files_after_a_rewrite` |
| `infrastructure/nix_writer.rs::foreign_imports_are_detected` | Un `imports` hors des régions est détecté | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/legacy_bugs.rs::foreign_imports_refuse_the_persistent_region_but_not_the_managed_one` |
| `infrastructure/nix_writer.rs::descriptions_are_escaped_for_nix` | Descriptions échappées (`\\`, `"`, `${`, caractères de contrôle) | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/properties.rs::account_lines_round_trip`, `crates/customized/tests/snapshots.rs::durable_state_with_unknown_app_and_escapes` |
| `infrastructure/nix_writer.rs::written_account_lines_are_read_back` | Les lignes de comptes écrites sont relues | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/properties.rs::account_lines_round_trip` |
| `infrastructure/nix_writer.rs::foreign_account_lines_are_not_managed` | Une ligne de compte d'une autre forme n'est pas considérée comme gérée | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/accounts.rs::merge_keeps_only_accounts_tracked_and_declared`, `panels/users/core/tests/parity.rs::accounts_outside_the_configuration_are_locked` |
| `infrastructure/nix_writer.rs::invalid_names_never_reach_the_file` | Un nom hors motif n'est jamais écrit | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/accounts.rs::names_follow_the_contract_patterns`, `panels/users/core/tests/parity.rs::groups_outside_the_catalog_are_refused_at_the_source` |

### `src/infrastructure/state.rs` (14)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/customized/tests/accounts.rs::names_follow_the_contract_patterns`, `panels/users/core/tests/parity.rs::groups_outside_the_catalog_are_refused_at_the_source` |
|---|---|---|---|---|
| `infrastructure/state.rs::running_desktop_is_detected_from_its_shell` | Bureau en place détecté par son shell (`gnome-shell`, `plasmashell`) dans le système courant | `panels/about/core/tests/` | TEST-13 | porté : `crates/customized/src/state.rs::configuration_values_and_desktop_detection` (test interne IMPL-14) |
| `infrastructure/state.rs::installed_desktop_and_edition_are_read_from_configuration` | Bureau et édition lus dans `configuration.nix` | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/src/state.rs::configuration_values_and_desktop_detection` (test interne IMPL-14) |
| `infrastructure/state.rs::configuration_key_sharing_a_prefix_is_ignored` | Une clé qui partage un préfixe (`glf.environment.typeX`) est ignorée | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/src/state.rs::configuration_values_and_desktop_detection` (test interne IMPL-14) |
| `infrastructure/state.rs::versioned_state_round_trip_preserves_unknown_app` | L'état durable fait l'aller-retour en gardant une application inconnue | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_parse.rs::every_state_file_is_read_and_rewritten_like_glf_customizer`, `crates/customized/tests/properties.rs::durable_state_round_trips` |
| `infrastructure/state.rs::newer_format_is_refused_instead_of_overwritten` | Un format d'état plus récent est refusé, jamais réécrit | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_parse.rs::future_state_is_refused_and_named` |
| `infrastructure/state.rs::legacy_values_overlay_without_removing_unknown_keys` | Les valeurs d'une ancienne région se superposent sans retirer les clés inconnues | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_parse.rs::every_customized_file_is_read_like_glf_customizer` |
| `infrastructure/state.rs::durable_state_without_advanced_is_unchanged` | Sans mode avancé, l'état durable est inchangé (format fc7d91f) | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_parse.rs::every_state_file_is_read_and_rewritten_like_glf_customizer` |
| `infrastructure/state.rs::advanced_block_round_trips_and_stays_readable_by_fc7d91f` | Le bloc `advanced` fait l'aller-retour et reste lisible par fc7d91f | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_parse.rs::every_state_file_is_read_and_rewritten_like_glf_customizer`, `crates/customized/tests/snapshots.rs::advanced_mode_on_and_off` |
| `infrastructure/state.rs::asleep_block_keeps_the_choices` | Un bloc en sommeil garde les choix | `crates/customized/tests/` | TEST-13 | porté : `panels/customization/core/tests/parity.rs::unchecking_puts_choices_asleep_or_forgets_an_untouched_mode`, `crates/customized/tests/snapshots.rs::advanced_mode_on_and_off` |
| `infrastructure/state.rs::misunderstood_block_is_preserved_verbatim` | Un bloc non compris est recopié tel quel | `crates/customized/tests/` | TEST-13 | **manquant** (aucun test d'un bloc `advanced` non compris recopié tel quel) |
| `infrastructure/state.rs::region_without_catalog_is_read_like_fc7d91f` | Sans catalogue avancé, la région est lue comme par fc7d91f | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_parse.rs::without_the_advanced_catalog_the_advanced_lines_are_not_read` |
| `infrastructure/state.rs::region_values_overlay_the_durable_block` | Les valeurs de la région priment sur le bloc durable | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_parse.rs::every_customized_file_is_read_like_glf_customizer` |
| `infrastructure/state.rs::persistent_values_round_trip_and_stay_readable_by_fc7d91f` | Les valeurs persistantes font l'aller-retour et restent lisibles par fc7d91f | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/properties.rs::persistent_rewrite_keeps_the_managed_region_bytes`, `crates/customized/tests/snapshots.rs::persistent_region_with_hostname_and_accounts` |
| `infrastructure/state.rs::managed_accounts_need_the_durable_list_and_the_region` | Un compte n'est géré que s'il est dans la liste durable **et** dans la région | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/accounts.rs::merge_keeps_only_accounts_tracked_and_declared` |

### `src/infrastructure/users.rs` (3)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/customized/tests/accounts.rs::merge_keeps_only_accounts_tracked_and_declared` |
|---|---|---|---|---|
| `infrastructure/users.rs::human_accounts_are_listed` | Comptes humains listés (UID ≥ 1000, hors nobody, shell valide) depuis `/etc/passwd` | `crates/system/tests/` (lecture commune des utilisateurs, §2.3) | TEST-02 | porté : `panels/users/core/tests/parity.rs::rows_groups_and_deletion_rules` |
| `infrastructure/users.rs::groups_and_admins_are_read` | Groupes et administrateurs (`wheel`, principal ou supplémentaire) lus depuis `/etc/group` | `crates/system/tests/` | TEST-02 | porté : `panels/users/core/tests/parity.rs::rows_groups_and_deletion_rules` |
| `infrastructure/users.rs::declared_users_come_from_nixos` | Comptes déclarés lus dans `/var/lib/nixos/declarative-users` | `crates/system/tests/` | TEST-02 | porté : `panels/users/core/tests/parity.rs::accounts_outside_the_configuration_are_locked` |

### `tests/apply_dry_run.rs` (5)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `panels/users/core/tests/parity.rs::accounts_outside_the_configuration_are_locked` |
|---|---|---|---|---|
| `tests/apply_dry_run.rs::created_account_is_written_without_its_password` | De bout en bout en `--dry-run` : compte créé écrit avec `hashedPasswordFile`, mot de passe absent de la sortie et des fichiers | `crates/helper/tests/` (`--dry-run`, `GLFOS_CC_ROOT`) | TEST-02 | porté : `panels/users/core/tests/parity.rs::the_password_is_nowhere_but_in_the_secret`, `crates/helper/tests/security.rs::secret_never_appears_in_events_files_or_last_apply` |
| `tests/apply_dry_run.rs::refused_passwords_are_never_echoed` | Mots de passe refusés (vide, trop court, mal formé) jamais recopiés ; code 2 | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/parity.rs::password_rules_are_refused_without_echoing_the_value`, `panels/users/core/tests/privileged.rs::a_weak_password_is_refused_without_echoing_it` |
| `tests/apply_dry_run.rs::root_refuses_invalid_requests_with_code_2` | Demandes invalides (nom de machine hors motif, `root`, groupe hors liste) refusées avec le code 2 | `crates/helper/tests/` | TEST-02 | porté : `panels/users/core/tests/privileged.rs::hostile_names_are_refused_by_every_action`, `panels/about/core/tests/parity.rs::a_catalog_pattern_other_than_the_contract_locks_the_name` |
| `tests/apply_dry_run.rs::accounts_and_hostname_are_never_dropped_silently` | Comptes et nom de machine jamais retirés en silence (sans catalogue, sans choix avancé) | `crates/helper/tests/` + `panels/users/core/tests/` | TEST-02, TEST-13 | porté : `panels/users/core/tests/parity.rs::the_hostname_and_the_other_panels_state_keys_are_kept`, `panels/about/core/tests/parity.rs::the_hostname_is_kept_when_the_advanced_mode_is_unchecked` |
| `tests/apply_dry_run.rs::foreign_imports_refuse_only_when_something_persists` | `imports` hors région : refus seulement s'il y a quelque chose de persistant à écrire | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/legacy_bugs.rs::foreign_imports_refuse_the_persistent_region_but_not_the_managed_one` |

## glfos-nix-samba

### `tests/domain/local_share_domain_test.py` (8)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/customized/tests/legacy_bugs.rs::foreign_imports_refuse_the_persistent_region_but_not_the_managed_one` |
|---|---|---|---|---|
| `local_share_domain_test.py::TestLocalShareDomainDedicatedAccount::test_load_detects_dedicated_account` | À la lecture, `valid users` réduit à un compte du groupe `nix-samba-share` devient un compte dédié | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::load_detects_dedicated_account` |
| `…::test_nix_content_uses_dedicated_account` | Partage à compte dédié : `valid users` = compte dédié, `force user` = propriétaire du dossier | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::nix_content_uses_dedicated_account` |
| `…::test_nix_content_guest_uses_folder_owner` | Accès invité : `guest only`, `force user` = propriétaire du dossier | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::nix_content_guest_uses_folder_owner` |
| `…::test_nix_content_specific_users_has_no_force_user` | Utilisateurs choisis : pas de `force user` | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::nix_content_specific_users_has_no_force_user` |
| `…::test_load_keeps_guest_force_user` | À la lecture, `force user` d'un partage invité est conservé | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::load_keeps_guest_force_user` |
| `…::test_user_name_validation` | Nom de compte dédié : minuscules, chiffres, `-`, `_` | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::user_name_validation` |
| `…::test_user_availability` | Un nom de compte déjà pris par un compte système est refusé | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::user_availability` |
| `…::test_account_actions_and_confirm` | Actions sur les comptes Samba (création, mot de passe, suppression) et confirmation | `panels/network-shares/core/tests/` (actions typées du helper) | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::account_actions_and_confirm` |

### `tests/domain/network_discovery_domain_test.py` (10)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `panels/network-shares/core/tests/parity.rs::account_actions_and_confirm` |
|---|---|---|---|---|
| `network_discovery_domain_test.py::TestNetworkDiscoveryDomain::test_discover_hosts_sorted_by_name` | Serveurs découverts (mDNS) triés par nom | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::discover_hosts_sorted_by_name` |
| `…::test_list_shares_hides_special_shares_and_sorts` | Partages spéciaux (`IPC$`, `admin$`) masqués, doublons retirés, liste triée | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::list_shares_hides_special_shares_and_sorts` |
| `…::test_list_shares_anonymous_without_credentials` | Sans identifiants : liste anonyme | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::list_shares_anonymous_without_credentials` |
| `…::test_list_shares_uses_credentials_file` | Liste des partages avec le fichier d'identifiants | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::list_shares_uses_credentials_file` |
| `…::test_typed_username_has_priority_over_credentials_file` | L'utilisateur saisi l'emporte sur le fichier d'identifiants | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::typed_username_has_priority_over_credentials_file` |
| `…::test_domain_in_typed_username` | Domaine dans l'utilisateur saisi (`DOMAINE\utilisateur`) | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::domain_in_typed_username` |
| `…::test_access_denied_is_propagated` | Un accès refusé est remonté tel quel | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::access_denied_is_propagated` |
| `…::test_parse_credentials_aliases` | Fichier d'identifiants : alias `user`→`username`, `pass`→`password`, `workgroup`→`domain`, commentaires ignorés | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::parse_credentials_aliases` |
| `…::test_split_remote_address` | Découpage `//hôte/partage` | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::split_remote_address_cases` |
| `…::test_build_remote_address` | Construction `//hôte/partage` | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::build_remote_address_cases` |

### `tests/domain/requirements_domain_test.py` (13)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `panels/network-shares/core/tests/parity.rs::build_remote_address_cases` |
|---|---|---|---|---|
| `requirements_domain_test.py::TestRequirementsDomain::test_get_config_file_path` | Chemin codé en dur de `customConfig/default.nix` | — | TEST-12 | obsolète : chemins fournis par la surcharge commune `GLFOS_CC_ROOT` (§8.3), testée par TEST-02 |
| `…::test_is_requirements_valid_no_imports_section` | `default.nix` sans `imports` : tous les imports samba à ajouter | `panels/network-shares/core/tests/` (détection de migration, §4.6) | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::no_imports_section_nothing_to_remove` |
| `…::test_is_requirements_valid_missing_samba_nix` | Import `./samba.nix` manquant détecté | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::only_samba_setup_and_server_imports_are_found` |
| `…::test_is_requirements_valid_missing_samba_setup_nix` | Import `./samba_setup.nix` manquant détecté | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::only_samba_and_server_imports_are_found` |
| `…::test_is_requirements_valid_missing_both_imports` | Les deux imports manquants détectés | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::only_one_import_is_found` |
| `…::test_is_requirements_valid_all_present` | Tous les imports présents : configuration valide | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::all_three_imports_are_found_and_removed` |
| `…::test_is_requirements_valid_with_path_prefix` | Import écrit avec un préfixe de chemin reconnu | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::imports_with_a_path_prefix_are_recognized` |
| `…::test_get_content_with_missing_imports` | Ajout ligne à ligne des imports manquants dans la liste existante | — | TEST-12 | obsolète : plus d'imports par application ; une seule ligne `./GLF-Apps` insérée par arbre syntaxique (`crates/nix`, §4.6), testée par TEST-02 sur le corpus |
| `…::test_get_content_with_missing_import_block` | Ajout d'un bloc `imports` en fin de fichier | — | TEST-12 | obsolète : idem (insertion unique de `./GLF-Apps`) |
| `…::test_get_content_with_missing_import_block_with_carriagereturn` | Idem avec fin de ligne `\r\n` | — | TEST-12 | obsolète : idem ; le cas `\r\n` est à garder dans les tests d'insertion de `crates/nix` (demande à TEST-02) |
| `…::test_fix_requirements_missing_imports_returns_file_writes` | La correction produit les écritures (`samba.nix`, `samba_setup.nix` avec `cifs-utils` et wrapper `mount.cifs`, `default.nix`) | `panels/network-shares/core/tests/` (fonctionnalité « prérequis » : `cifs-utils` + wrapper dans `GLF-Apps/network-shares/samba.nix`) | TEST-12 | porté : `panels/network-shares/core/tests/parity.rs::prerequisites_are_written_in_the_managed_client_file` |
| `…::test_fix_requirements_skips_existing_files` | Les fichiers déjà présents ne sont pas réécrits | — | TEST-12 | obsolète : `GLF-Apps/` est entièrement régénérée (§4.6) ; l'équivalent est l'idempotence de la migration (suite de contrat, TEST-01) |
| `…::test_remove_samba_imports_returns_file_write` | Retrait des imports samba de `default.nix` quand plus aucun partage | `crates/nix/tests/` (retrait des anciens imports à la migration, §4.6 étape 3) | TEST-02 | porté : `crates/nix/tests/corpus.rs::legacy_imports_are_removed_only_from_the_imports_list`, `panels/network-shares/core/tests/characterization.rs::legacy_samba_imports_are_detected_like_the_old_application` |

### `tests/ui/` (2 scripts)

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/nix/tests/corpus.rs::legacy_imports_are_removed_only_from_the_imports_list`, `panels/network-shares/core/tests/characterization.rs::legacy_samba_imports_are_detected_like_the_old_application` |
|---|---|---|---|---|
| `tests/ui/rebuild_output_test.py` (script) | Dialogue de reconstruction : journal complet pour chaque code de sortie (0, 1, 126), journal stable après la fin du flux, bouton Fermer actif, « Redémarrer » visible seulement en cas de succès | `crates/ui-kit/tests/` (dialogue de reconstruction commun) | TEST-20 | porté : `crates/ui-kit/tests/widgets.rs::rebuild_exit_codes`, `::rebuild_stable`, `::rebuild_not_closable` (scénarios de `widgets_headless`) |
| `tests/ui/icon_theme_test.py` (script) | Toutes les icônes `*-symbolic` utilisées se résolvent même sans Adwaita dans le chemin du thème (bureau KDE/Breeze) | `crates/app/tests/` (icônes de l'application et des panneaux) | TEST-20 | porté : `crates/app/tests/icons.rs::symbolic_icons_resolve_in_the_theme` |

## glf-scx

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `crates/app/tests/icons.rs::symbolic_icons_resolve_in_the_theme` |
|---|---|---|---|---|
| `src/lib.rs::tests::boot_choice_round_trip` | Fichier de démarrage `/var/lib/glf-scx/config.toml` : `to_toml` puis `parse` redonnent le même choix | `panels/scheduler/core/tests/` | TEST-10 | porté : `panels/scheduler/core/tests/boot_file.rs::boot_choice_round_trip` |
| `src/lib.rs::tests::boot_choice_rejects_unknown_scheduler` | Ordonnanceur hors liste ou fichier vide : aucun choix lu | `panels/scheduler/core/tests/` | TEST-10 | porté : `panels/scheduler/core/tests/boot_file.rs::boot_choice_rejects_unknown_scheduler` |
| `src/lib.rs::tests::modes_match_scx_loader_numbers` | Numéros D-Bus des modes (`Gaming` = 1, `LowLatency` = 3, 9 inconnu) ; aller-retour des noms CLI et TOML | `panels/scheduler/core/tests/` | TEST-10 | porté : `panels/scheduler/core/tests/boot_file.rs::modes_match_scx_loader_numbers` |

## nix-disk

| Fichier et test | Comportement vérifié | Destination | Agent | porté : `panels/scheduler/core/tests/boot_file.rs::modes_match_scx_loader_numbers` |
|---|---|---|---|---|
| `src/utils/disk_writer.rs::tests::test_filesystem_options` | Options de montage : btrfs `compress=zstd` + `x-gvfs-show` ; pas de `x-gvfs-show` pour `/` | `panels/disks/core/tests/` | TEST-11 | porté : `panels/disks/core/tests/parity.rs::mount_options_per_filesystem` |

## nix-firewall-mngt

Aucun test. La spec (§8.2) demande des tests écrits **avant** le portage sur
le comportement actuel : ce sont les résultats de caractérisation de
`tests/corpus/expected/legacy/nix-firewall-mngt/` (annexe A), que TEST-10
transforme en tests du panneau Pare-feu.

---

## Annexe A — Caractérisation des anciennes applications

Résultats produits par `tools/legacy-harness/run.sh` sur `tests/corpus/`.
Chaque résultat est un comportement à **reproduire** dans le panneau porté,
ou un écart **voulu** à justifier (spec §6 « Changements ») dans la colonne
État. Les comportements notables (bogues hérités) sont listés dans
`tests/corpus/README.md`.

| Résultats | Comportement figé | Destination | Agent | État |
|---|---|---|---|---|
| `nix-firewall-mngt/parse/*.json` (11) | Lecture des `firewall.nix` réels et construits : règles, noms `# nfm:`, fusion TCP+UDP, presets reconnus, interfaces de confiance ; réécriture sans changement | `panels/firewall/core/tests/` (migration) | TEST-10 | porté : `panels/firewall/core/tests/parity.rs::corpus_open_ports_match_legacy`, `::corpus_names_match_legacy_when_named`, `::corpus_reads_are_stable_after_rewrite` ; écarts voulus : `::deviation_*` |
| `nix-firewall-mngt/generate/*.json` (8) | Nix écrit pour un jeu de règles (ports triés et dédoublonnés, plages, règles désactivées non écrites) | `panels/firewall/core/tests/` (comparaison sémantique : mêmes ports ouverts) | TEST-10 | porté : `panels/firewall/core/tests/system.rs::legacy_generate_scenarios_open_the_same_ports` |
| `nix-firewall-mngt/inject-import/*.json` (14) | Ancienne insertion de `./firewall.nix` dans `default.nix` | `crates/nix/tests/` (migration : retrait de `./firewall.nix`) | TEST-02 | porté : `crates/nix/tests/corpus.rs::legacy_imports_are_removed_only_from_the_imports_list`, `crates/nix/tests/corpus.rs::glf_apps_import_on_the_whole_customconfig_default_corpus`, `panels/firewall/core/tests/system.rs::v0_migration_on_whole_corpus_loses_no_port` |
| `nix-firewall-mngt/presets.json` | Catégories et presets proposés, interfaces proposées | `panels/firewall/core/tests/` | TEST-10 | porté : `panels/firewall/core/tests/validation.rs::catalog_matches_legacy_presets` |
| `nix-disk/parse/*.json` (7) | Lecture des `fileSystems` (plusieurs points par partition, points critiques) ; réécriture sans disque | `panels/disks/core/tests/` (migration depuis `hardware-configuration.nix`) | TEST-11 | porté : `panels/disks/core/tests/parity.rs::reading_matches_legacy_on_the_corpus`, `panels/disks/core/tests/migration.rs::every_corpus_file_loads_ready` |
| `nix-disk/write/*.json` (9) | Nix écrit par partition et par système de fichiers (options), points critiques préservés, partitions manquantes | `panels/disks/core/tests/` | TEST-11 | porté : `panels/disks/core/tests/parity.rs::written_options_match_legacy_write_characterization`, `panels/disks/core/tests/generation.rs::snapshot_every_filesystem_type` |
| `glfos-nix-samba/parse/*.json` (8) | Lecture des `samba*.nix` (évaluation à arguments factices), dépôts du domaine, réécriture | `panels/network-shares/core/tests/` (migration) | TEST-12 | porté : `panels/network-shares/core/tests/characterization.rs::client_files_are_read_like_the_old_application`, `::server_files_are_read_like_the_old_application` (écarts voulus : `::deviations_are_degraded_and_never_emptied`) |
| `glfos-nix-samba/generate/*.json` (5) | `samba.nix` et `samba-server.nix` écrits (options imposées, comptes dédiés, service des mots de passe en attente) | `panels/network-shares/core/tests/` | TEST-12 | porté : `panels/network-shares/core/tests/characterization.rs::generated_client_files_match_the_old_ones`, `::generated_server_files_match_the_old_ones` |
| `glfos-nix-samba/requirements/*.json` (14) | Détection et ajout des imports samba dans `default.nix` | `panels/network-shares/core/tests/` (détection) ; `crates/nix/tests/` (retrait) | TEST-12, TEST-02 | porté : `panels/network-shares/core/tests/characterization.rs::legacy_samba_imports_are_detected_like_the_old_application` ; retrait : `crates/nix/tests/corpus.rs::legacy_imports_are_removed_only_from_the_imports_list` |
| `glf-scx/parse/*.json` (6), `glf-scx/format.json` | Format exact du fichier de démarrage, ordonnanceurs proposés, modes | `panels/scheduler/core/tests/` | TEST-10 | porté : `panels/scheduler/core/tests/boot_file.rs::corpus_parse_matches_legacy`, `::written_files_are_byte_identical_to_glf_scx`, `::constants_match_legacy_format` |
| `glf-customizer/parse-customized/*.json` (7) | Lecture de `customized.nix` de plusieurs versions (0.1 à 0.3) | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_parse.rs::every_customized_file_is_read_like_glf_customizer` |
| `glf-customizer/parse-state/*.json` (6) | Lecture et réécriture de `glf-customizer-state.nix` (format v1, futur refusé) | `crates/customized/tests/` | TEST-13 | porté : `crates/customized/tests/parity_parse.rs::every_state_file_is_read_and_rewritten_like_glf_customizer`, `::future_state_is_refused_and_named` |
| `glf-customizer/apply-dry-run/*.json` (16) | `customized.nix` et état réécrits à partir d'un état donné : formats **inchangés** (spec §6.4) | `crates/customized/tests/` + `crates/helper/tests/` | TEST-13, TEST-02 | porté : `crates/customized/tests/parity_apply.rs::successful_scenarios_write_the_same_bytes_as_glf_customizer`, `::refused_scenarios_are_refused_before_anything_is_written`, `::the_two_scenarios_with_a_deliberate_difference_are_listed` ; côté helper : `crates/helper/tests/security.rs` |

---

## Annexe B — Liste de parité fonctionnelle

Fonctions de chaque ancienne application **telles qu'un utilisateur les
voit**. Les agents de panneau et la QA s'en servent : chaque ligne doit
exister dans le panneau porté, ou être marquée comme changement voulu (spec
§6, « Changements ») dans la colonne Remarque.

### nix-firewall-mngt 1.0.9 → panneau Pare-feu

| # | Fonction visible | Remarque pour le portage | Couverture par les tests |
|---|---|---|---|
| F1 | Interrupteur « Enable NixOS firewall protection » (activer/désactiver le pare-feu) | | partiel : `panels/firewall/core/tests/parity.rs::empty_module_is_enabled_with_no_rule`, `::deviation_enable_trap_is_degraded_not_disabled` (cœur ; interface non testée) |
| F2 | Liste des règles actives avec nom, protocole et ports (« SSH (TCP 22) ») ; message « No firewall rule configured » si vide | | partiel : `panels/firewall/core/tests/parity.rs::corpus_open_ports_match_legacy` (cœur ; message « aucune règle » : interface) |
| F3 | Ajouter une règle : nom obligatoire, protocole TCP / UDP / TCP+UDP, port unique, plage (De/À) ou ports multiples séparés par des virgules | | porté : `panels/firewall/core/tests/validation.rs::port_list_parsing`, `::port_bounds` |
| F4 | Validation : port 1–65535, plage avec début < fin, nom non vide, au moins un port | Doublons : à ajouter (spec §6.1), l'ancienne application ne les refuse pas | porté : `panels/firewall/core/tests/validation.rs::port_bounds`, `::name_rules`, `::duplicates_are_refused` |
| F5 | Modifier une règle (même dialogue, pré-rempli) | | partiel : `panels/firewall/core/tests/validation.rs::key_round_trip` (cœur ; dialogue : interface non testée) |
| F6 | Supprimer une règle | | partiel : `panels/firewall/core/tests/system.rs::round_trip_arbitrary_rules` (cœur ; interface non testée) |
| F7 | Activation individuelle d'une règle | L'ancienne application **n'écrit pas** les règles désactivées : elles disparaissent au rechargement. Le panneau les garde dans `settings.json` (changement voulu) | porté : `panels/firewall/core/tests/system.rs::disabled_rule_is_kept_in_settings_but_not_opened` |
| F8 | Presets par catégorie (Services courants : SSH, HTTP/HTTPS, DNS ; Gaming : Steam, Sunshine/Moonlight, Minecraft ; Connectivité : KDE Connect, Syncthing, Samba TCP/UDP, LocalSend), sélection multiple « Add selection » | Liste exacte : `expected/legacy/nix-firewall-mngt/presets.json` | porté : `panels/firewall/core/tests/validation.rs::catalog_matches_legacy_presets`, `::every_preset_is_recognized_alone_and_valid` |
| F9 | Reconnaissance des presets dans une configuration existante (règles nommées d'après le preset) | | porté : `panels/firewall/core/tests/parity.rs::hand_written_presets_are_recognized` |
| F10 | Interfaces de confiance : liste, ajout (saisie libre + propositions docker0, virbr0, br0), suppression, message si vide | | partiel : `panels/firewall/core/tests/parity.rs::corpus_open_ports_match_legacy` (interfaces de confiance lues ; saisie : interface non testée) |
| F11 | Noms de règles personnalisés conservés d'un lancement à l'autre (commentaires `# nfm:`) | Migration des `# nfm:` vers `settings.json` (spec §4.5) | porté : `panels/firewall/core/tests/system.rs::v0_migration_keeps_nfm_names` |
| F12 | « Save and Rebuild » : écriture de `customConfig/firewall.nix`, import dans `default.nix`, `sudo nixos-rebuild switch` dans un terminal | Remplacé par le pipeline commun (§5) ; plus de terminal | porté : `crates/helper/tests/pipeline.rs::code_0_commits_the_transaction_and_runs_after_rebuild_actions`, `nix/tests/vm-apply` (VM) |
| F13 | Messages de réussite / d'échec de la reconstruction | Dialogue de reconstruction commun | partiel : `crates/ui-kit/tests/widgets.rs::rebuild_exit_codes` (dialogue commun) |
| F14 | Réglage d'apparence propre (Système / Clair / Sombre) | Supprimé : le Control Center suit le thème du système (§6.1) | sans objet (changement voulu : fonction supprimée) |

### nix-disk 2.3.5 → panneau Disques

| # | Fonction visible | Remarque pour le portage | Couverture par les tests |
|---|---|---|---|
| D1 | Écran de bienvenue « Bienvenue dans Nix-disk » au premier lancement | À trancher par IMPL-12 (pas de fenêtre propre dans le Control Center) | à trancher (IMPL-12) : aucun test |
| D2 | Liste des disques (taille en Go) et de leurs partitions (système de fichiers, étiquette, points de montage, « Non montée ») | `lsblk --json` (§6.2) ; cas réels dans `tests/corpus/lsblk/` | porté : `panels/disks/core/tests/lsblk.rs::real_laptop_capture`, `::constructed_capture_luks_ntfs_btrfs_usb` |
| D3 | Disques et partitions système (`/`, `/boot`, `/boot/efi`, `/nix`, `/nix/store`) non modifiables ; messages « Aucun disque gérable », « Aucune partition gérable » | | porté : `panels/disks/core/tests/parity.rs::critical_mount_points_are_locked`, `panels/disks/core/tests/lsblk.rs::nvme_btrfs_subvolumes_locks_the_system_disk` |
| D4 | Ajouter un point de montage à une partition (défaut `/media/…`), confirmation « Do you really want to add the mount point '%s'? » | | partiel : `panels/disks/core/tests/parity.rs::several_mount_points_per_partition_and_default_suggestion` (cœur ; confirmation : interface non testée) |
| D5 | Plusieurs points de montage par partition | | porté : `panels/disks/core/tests/parity.rs::several_mount_points_per_partition_and_default_suggestion` |
| D6 | Supprimer un point de montage, avec confirmation | | partiel : `panels/disks/core/tests/parity.rs::no_mount_is_silently_dropped` (cœur ; confirmation : interface non testée) |
| D7 | Options de montage automatiques selon le système de fichiers (btrfs `compress=zstd` ; NTFS `uid=1000,gid=100,umask=022` ; `nofail`, `x-gvfs-show`) | Valeurs exactes : `expected/legacy/nix-disk/write/fs-options-per-type.json` | porté : `panels/disks/core/tests/parity.rs::mount_options_per_filesystem`, `::written_options_match_legacy_write_characterization` |
| D8 | Aperçu de la configuration générée avant application | Remplacé par le résumé des modifications en attente (§3.3) | sans objet (remplacé par le résumé des modifications en attente) |
| D9 | Partitions configurées mais absentes : dialogue « Partitions Manquantes Détectées », retirer ou « Garder dans la Configuration » | | porté : `panels/disks/core/tests/parity.rs::missing_partitions_are_detected_and_removal_proposed` |
| D10 | Formater un disque : GPT + ext4, nom de volume obligatoire, propriétaire = utilisateur courant, avertissement « ATTENTION », message de réussite / d'échec | Action immédiate du helper (§5.6) | porté : `panels/disks/core/tests/format_safety.rs::happy_path_runs_exactly_the_expected_commands_on_fakes` et 20 autres tests de refus |
| D11 | Enregistrer et reconstruire (`sudo nixos-rebuild switch [--flake]` dans un terminal, détection de l'attribut flake) | Pipeline commun ; écriture dans `GLF-Apps/disks/disks.nix` au lieu de `hardware-configuration.nix` (§6.2) | porté : `panels/disks/core/tests/migration.rs::nix_evaluation_gives_the_same_file_systems`, `crates/helper/tests/pipeline.rs::code_0_commits_the_transaction_and_runs_after_rebuild_actions` |
| D12 | Réglage d'apparence propre | Supprimé (thème du système) | sans objet (changement voulu) |
| — | Limite actuelle : un disque formaté **sans table de partitions** (système de fichiers sur `/dev/sdX`) n'est pas proposé | Cas réel dans `lsblk/glfos-laptop-real-anon.json` ; à décider par IMPL-12 | porté : `panels/disks/core/tests/lsblk.rs::disk_without_partition_table_is_offered` |

### glfos-nix-samba 1.4.0 → panneau Partages réseau

| # | Fonction visible | Remarque pour le portage | Couverture par les tests |
|---|---|---|---|
| S1 | Liste des partages distants (« Remote Shares ») : point de montage, adresse, libellé | | partiel : `panels/network-shares/core/tests/characterization.rs::client_files_are_read_like_the_old_application` (cœur ; liste : interface non testée) |
| S2 | Ajouter / modifier / supprimer un partage distant (confirmation de suppression) | | partiel : `panels/network-shares/core/tests/props.rs::accepted_remote_shares_give_valid_nix_and_round_trip` (cœur ; confirmation : interface non testée) |
| S3 | Adresse `//hôte/partage`, point de montage absolu (choix du dossier), type de système de fichiers | | porté : `panels/network-shares/core/tests/validation.rs::remote_addresses`, `::mount_points` |
| S4 | Identifiants : fichier d'identifiants (choix ou création « Create credentials file », `0600`) | Création dans `/etc/samba/credentials/` par défaut ; chemin sous `/etc/nixos` refusé (§6.3) | porté : `panels/network-shares/core/tests/root_actions.rs::credentials_file_is_0600_in_a_0755_directory`, `panels/network-shares/core/tests/validation.rs::credentials_paths` |
| S5 | UID / GID, montage automatique au démarrage ou « Mount on access » (automount systemd), délais (inactivité, périphérique, montage) | | porté : `panels/network-shares/core/tests/validation.rs::timeouts_accept_seconds_minutes_and_hours`, `::uid_and_gid_are_numbers_or_kept_as_free_options`, `panels/network-shares/core/tests/characterization.rs::generated_client_adds_automount_in_boot_mode` |
| S6 | Parcourir le réseau : recherche des serveurs (mDNS), « Search again », liste des partages d'un serveur (anonyme, fichier d'identifiants ou utilisateur saisi, domaine) | | porté : `panels/network-shares/core/tests/discovery.rs` (16 tests : smbclient, mDNS, erreurs) ; « Search again » : interface non testée |
| S7 | Signet dans le gestionnaire de fichiers (GTK ou KDE) avec le libellé du partage | | porté : `panels/network-shares/core/tests/validation.rs::bookmark_operations_apply_on_gtk_and_kde_desktops`, `::bookmark_plan_is_minimal_and_targeted` |
| S8 | Raccourci sur le bureau (option par partage) | | porté : `panels/network-shares/core/tests/validation.rs::bookmarks_follow_a_successful_apply_only` (raccourci bureau avec les signets) |
| S9 | Liste des partages locaux (« Local Shares ») : ajouter / modifier / supprimer | | partiel : `panels/network-shares/core/tests/parity.rs::nix_content_uses_dedicated_account` (cœur ; liste : interface non testée) |
| S10 | Partage local : dossier, nom, commentaire, lecture seule, accès invité / utilisateurs choisis / compte dédié au partage (nom, mot de passe, confirmation ; « laisser vide pour garder ») | Comptes et mots de passe par actions typées du helper (§6.3) | porté : `panels/network-shares/core/tests/parity.rs::nix_content_*`, `panels/network-shares/core/tests/root_actions.rs::set_password_gives_it_on_stdin_only`, `panels/network-shares/core/tests/secrets.rs::a_dedicated_account_password_only_travels_in_the_secret_store` |
| S11 | Vérification de la configuration (« NixOS Configuration Warning ») et correction automatique (imports, `samba_setup.nix` : `cifs-utils` + wrapper `mount.cifs`) | Prérequis générés dans `GLF-Apps/network-shares/samba.nix` | porté : `panels/network-shares/core/tests/parity.rs::prerequisites_are_written_in_the_managed_client_file`, `panels/network-shares/core/tests/system.rs::migration_of_remote_shares_loses_nothing` |
| S12 | Retrait des imports inutilisés quand plus aucun partage | Sans objet (une seule ligne `./GLF-Apps`) | porté : `panels/network-shares/core/tests/parity.rs::all_three_imports_are_found_and_removed` (migration v0 : retrait) |
| S13 | Enregistrer : reconstruction `boot` avec journal en direct, « Reboot now », message si une autre mise à jour tourne, annulation de l'authentification | Pipeline commun ; mode à confirmer (§11 question 1) | porté : `crates/helper/tests/pipeline.rs::boot_mode_reports_reboot_required`, `::held_lock_is_awaited_then_application_resumes`, `crates/ui-kit/tests/widgets.rs::update_wait` |
| S14 | Avertissement en quittant avec des modifications non enregistrées (« Quit without saving ») | Barre des modifications en attente (§3.3) | non testé : interface (barre des modifications en attente) |

### glf-scx 0.1.0 → panneau Processeur

| # | Fonction visible | Remarque pour le portage | Couverture par les tests |
|---|---|---|---|
| X1 | Interrupteur d'activation de l'ordonnanceur sched-ext, état réel relu toutes les 2 s | Seulement quand le panneau est visible (§6.6) | partiel : `panels/scheduler/core/tests/service.rs::polling_does_not_write_anything`, `::state_change_after_delay_is_seen_by_a_later_poll` (minuteur visible seulement : non testé, voir status TEST-10) |
| X2 | Choix de l'ordonnanceur : LAVD (recommandé jeu), BPFLand, Cosmos, P2DQ, Flash, Rusty, avec description | Liste exacte : `expected/legacy/glf-scx/format.json` | porté : `panels/scheduler/core/tests/boot_file.rs::constants_match_legacy_format` |
| X3 | Choix du mode en cartes : Jeu, Faible latence, Économie d'énergie, Auto | Mode `Server` existe côté `scx_loader` mais n'est pas proposé | porté : `panels/scheduler/core/tests/boot_file.rs::modes_match_scx_loader_numbers`, `panels/scheduler/core/tests/service.rs::unsupported_mode_falls_back_to_auto` |
| X4 | Ordonnanceur au démarrage : enregistrer le choix courant ou revenir au défaut (`pkexec glf-scx-boot set|clear`) | Actions immédiates `SetBootScheduler` / `ClearBootScheduler` du helper commun | porté : `panels/scheduler/core/tests/handler.rs::set_writes_exactly_the_glf_scx_boot_format`, `::clear_removes_only_the_boot_file`, `panels/scheduler/core/tests/service.rs::saved_boot_choice_follows_changes_and_clears_on_stop` |
| X5 | Message si `scx_loader` est absent ou si le noyau ne gère pas sched-ext | | porté : `panels/scheduler/core/tests/service.rs::loader_absent_is_a_health_message_not_an_empty_state`, `::kernel_without_sched_ext_is_reported` |
| X6 | Message si polkit refuse | | porté : `panels/scheduler/core/tests/service.rs::polkit_refusal_is_denied_and_changes_nothing` |

### glf-customizer 0.3.1 → panneaux Personnalisation, Utilisateurs, À propos

| # | Fonction visible | Panneau | Remarque pour le portage | Couverture par les tests |
|---|---|---|---|---|
| C1 | Choix de l'édition (profil : mini, standard, studio, studio-pro, streamers) ; défaut = `glf.environment.edition` | Personnalisation | | porté : `panels/customization/core/tests/parity.rs::profile_app_defaults_are_applied` |
| C2 | Groupes de modules activables, dépliables, avec sous-sections ; interrupteur par application | Personnalisation | Catalogue réel : `tests/corpus/customizer-catalog/catalog.json` | porté : `panels/customization/core/tests/parity.rs::active_group_apps_are_written_explicitly`, `crates/customized/tests/catalogs.rs::apps_by_section_keeps_declared_order_and_unsectioned_first_in_the_real_catalog` |
| C3 | Choix du bureau (GNOME / Plasma), défaut = bureau en place ; changement → reconstruction `boot` et proposition de redémarrage | Personnalisation | | porté : `panels/customization/core/tests/behaviour.rs::the_channel_change_only_touches_flake_nix` (canal) ; bureau et `boot` : `crates/customized/src` / `panels/customization/core/src` `desktop_and_channel_changes_need_a_boot_rebuild` (test interne IMPL-14) |
| C4 | Choix du canal (main / testing) ; canal non géré ignoré | Personnalisation | | porté : `panels/customization/core/tests/behaviour.rs::the_channel_change_only_touches_flake_nix`, `crates/nix/tests/corpus.rs::flakes_of_the_corpus` |
| C5 | Mode avancé (case), onglet « Options avancées » : réglages `enum` (ressources et durée des mises à jour automatiques, animation de démarrage) | Personnalisation | `advanced.json` réel dans le corpus | porté : `crates/customized/tests/catalogs.rs::contract_catalog_is_read_in_order`, `panels/customization/core/tests/parity.rs::region_assignments_follow_the_checkbox` |
| C6 | Nom de la machine, validé à la saisie (motif du catalogue) | À propos | Écrit dans la région persistante de `customized.nix` | porté : `panels/about/core/tests/parity.rs::the_hostname_is_validated_live_with_the_catalog_pattern` |
| C7 | Comptes : liste, création (nom, description, administrateur, groupes, mot de passe + confirmation), modification des groupes, suppression avec choix de garder ou non le dossier personnel | Utilisateurs | | porté : `panels/users/core/tests/parity.rs::the_plan_creates_keeps_and_deletes`, `::the_personal_folder_decision_travels_in_the_root_action` |
| C8 | Gardes de suppression : processus de l'utilisateur, montages de session | Utilisateurs | Helper | porté : `panels/users/core/tests/privileged.rs::the_folder_is_kept_when_the_account_still_exists`, `::a_real_mount_below_the_home_keeps_the_folder`, `::processes_are_chosen_by_real_uid_of_the_deleted_account_only` |
| C9 | Application : `pkexec glf-customizer --apply`, journal en direct, `glf-update --apply-config`, repli `nixos-rebuild`, proposition de redémarrage | (pipeline) | Pipeline commun ; formats `customized.nix` et état **inchangés** | porté : `crates/customized/tests/parity_apply.rs::successful_scenarios_write_the_same_bytes_as_glf_customizer`, `crates/helper/tests/pipeline.rs::fallback_nixos_rebuild_when_customizer_files_are_missing`, `nix/tests/vm-apply` (VM) |
| C10 | Mode `--dump` (diagnostic : catalogue, état, mode avancé) | — | À décider (outil de diagnostic du Control Center ?) | à trancher : aucun test |
| C11 | Version de GLF OS, canal, génération, bureau en lecture seule | À propos | Nouveau dans le Control Center (§6.7) | porté : `panels/about/core/tests/parity.rs::system_information_is_read_from_os_release_and_the_flake`, `::a_missing_information_is_unknown_never_empty` |
