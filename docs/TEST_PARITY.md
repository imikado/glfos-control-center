# Parité des tests des anciennes applications

Ce document suit la reprise de **chaque** test des cinq anciennes applications
dans le Control Center (spec §8.2, « Reprise des tests existants » ; §10,
conditions communes). Il est vérifié en revue à chaque jalon : aucune fonction
d'une ancienne application n'est retirée tant que son test équivalent n'est
pas vert ici.

- **Rédacteur unique** : TEST-00. Les agents TEST demandent un changement
  d'état par `requests/REQ-<ID>-…` adressée à TEST-00, ou TEST-00 le relève
  dans leur statut (`status/<ID>.md`).
- **États** : `à porter` ; `porté : <chemin du test>` ; `obsolète : <raison>`.
- **Destinations** (spec §4.2, §4.8) : `panels/<id>/core/tests/` pour le
  domaine d'un panneau, `crates/<crate>/tests/` pour le socle. Le nom exact du
  fichier est laissé à l'agent TEST responsable.
- Sources (lecture seule) : `/home/mika/code/github/glf/apps/<application>`,
  versions et commits relevés dans `tests/corpus/expected/legacy/*/_meta.json`
  (glf-customizer 0.3.1 `c49daa8`, glfos-nix-samba 1.4.0 `1b93d80`, glf-scx 0.1.0 `7376207`, nix-disk 2.3.5 `8a5b400`,
  nix-firewall-mngt 1.0.9 `d589f97`).

## Synthèse

| Application | Tests existants | À porter | Obsolètes | Portés | Agents |
|---|---|---|---|---|---|
| glf-customizer | 110 (105 `#[test]` dans `src/`, 5 dans `tests/apply_dry_run.rs`) | 110 | 0 | 0 | TEST-13, TEST-02 |
| glfos-nix-samba | 31 méthodes `unittest` (`tests/domain/`) + 2 scripts (`tests/ui/`) | 28 | 5 | 0 | TEST-12, TEST-02, TEST-20 |
| glf-scx | 3 | 3 | 0 | 0 | TEST-10 |
| nix-disk | 1 | 1 | 0 | 0 | TEST-11 |
| nix-firewall-mngt | 0 (remplacés par la caractérisation, annexe A) | — | — | — | TEST-10 |
| **Total** | **147** | **142** | **5** | **0** | |

## glf-customizer

### `src/application/state.rs` (15)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `application/state.rs::profile_app_defaults_are_applied` | Les applications prennent la valeur par défaut que leur donne le profil choisi | `panels/customization/core/tests/` | TEST-13 | à porter |
| `application/state.rs::active_group_apps_are_written_explicitly` | Les applications d'un groupe actif sont écrites explicitement dans les surcharges | `panels/customization/core/tests/` | TEST-13 | à porter |
| `application/state.rs::saved_selections_survive_catalog_default_changes` | Un choix enregistré survit à un changement de valeur par défaut du catalogue | `panels/customization/core/tests/` | TEST-13 | à porter |
| `application/state.rs::old_persisted_app_override_keeps_priority` | Une ancienne surcharge d'application enregistrée garde la priorité sur le profil | `panels/customization/core/tests/` | TEST-13 | à porter |
| `application/state.rs::advanced_state_is_ignored_without_catalog` | Sans catalogue avancé, l'état avancé est ignoré (mode invisible) | `panels/customization/core/tests/` | TEST-13 | à porter |
| `application/state.rs::advanced_state_keeps_only_valid_choices` | Seuls les choix avancés présents dans le catalogue sont gardés | `panels/customization/core/tests/` | TEST-13 | à porter |
| `application/state.rs::unchecking_puts_choices_asleep_or_forgets_an_untouched_mode` | Décocher le mode avancé met les choix en sommeil, ou oublie un mode jamais touché | `panels/customization/core/tests/` | TEST-13 | à porter |
| `application/state.rs::a_restart_keeps_the_personal_folder_of_a_deleted_account` | Après redémarrage de l'interface, la décision de garder le dossier personnel d'un compte supprimé est conservée | `panels/users/core/tests/` | TEST-13 | à porter |
| `application/state.rs::nothing_is_sent_while_the_mode_was_never_known` | Aucun argument avancé n'est envoyé tant que le mode n'a jamais été connu | `panels/customization/core/tests/` | TEST-13 | à porter |
| `application/state.rs::hostname_is_validated_live_and_kept_when_unchecked` | Le nom de machine est validé à la saisie et gardé quand le mode avancé est décoché | `panels/about/core/tests/` | TEST-13 | à porter |
| `application/state.rs::rows_groups_and_deletion_rules` | Lignes de comptes, groupes proposés et règles de suppression (compte courant, admin) | `panels/users/core/tests/` | TEST-13 | à porter |
| `application/state.rs::created_and_deleted_accounts_reach_argv_and_stdin` | Comptes créés/supprimés : noms en arguments, mots de passe sur l'entrée standard seulement | `panels/users/core/tests/` | TEST-13 | à porter |
| `application/state.rs::groups_no_longer_offered_are_not_sent` | Un groupe qui n'est plus proposé par le catalogue n'est pas envoyé | `panels/users/core/tests/` | TEST-13 | à porter |
| `application/state.rs::accounts_outside_the_configuration_are_locked` | Les comptes non déclarés dans la configuration sont verrouillés (non modifiables) | `panels/users/core/tests/` | TEST-13 | à porter |
| `application/state.rs::pending_creation_can_be_cancelled` | Une création de compte en attente peut être annulée | `panels/users/core/tests/` | TEST-13 | à porter |

### `src/domain/accounts.rs` (8)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `domain/accounts.rs::names_follow_the_contract_patterns` | Noms de comptes et de groupes conformes au motif du contrat ; noms réservés refusés | `panels/users/core/tests/` | TEST-13 | à porter |
| `domain/accounts.rs::hostname_matches_the_published_pattern` | Nom de machine conforme au motif publié par le catalogue | `panels/about/core/tests/` | TEST-13 | à porter |
| `domain/accounts.rs::description_and_password_rules` | Règles de description (caractères) et de mot de passe (longueur, caractères interdits) | `panels/users/core/tests/` | TEST-13 | à porter |
| `domain/accounts.rs::secret_never_shows_its_bytes` | Un secret n'apparaît jamais dans `Debug`/`Display` | `crates/helper/tests/` (type secret du protocole) | TEST-02 | à porter |
| `domain/accounts.rs::secret_is_read_without_reallocation` | Lecture d'un secret sans réallocation (aucune copie laissée en mémoire) | `crates/helper/tests/` | TEST-02 | à porter |
| `domain/accounts.rs::admin_comes_first_in_extra_groups` | `wheel` est placé en tête de `extraGroups` pour un administrateur | `panels/users/core/tests/` | TEST-13 | à porter |
| `domain/accounts.rs::durable_values_round_trip_through_merge` | Les valeurs durables des comptes font l'aller-retour par la fusion | `panels/users/core/tests/` | TEST-13 | à porter |
| `domain/accounts.rs::merge_keeps_only_accounts_tracked_and_declared` | La fusion ne garde que les comptes suivis et déclarés | `panels/users/core/tests/` | TEST-13 | à porter |

### `src/domain/advanced.rs` (11)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `domain/advanced.rs::contract_catalog_is_read_in_order` | Le catalogue `advanced.json` est lu dans l'ordre déclaré | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::contract_persistent_entries_are_read` | Les entrées `persistent` sont reconnues | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::invalid_persistent_entries_are_ignored` | Une entrée persistante invalide est ignorée | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::persistent_entries_are_written_whatever_the_checkbox` | Les entrées persistantes sont écrites que le mode soit coché ou non | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::startup_animation_stays_written_and_requires_a_restart` | L'animation de démarrage reste écrite et demande un redémarrage (`boot`) | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::boot_text_entry_requires_a_restart_when_it_changes` | Une entrée texte d'activation `boot` demande un redémarrage seulement si elle change | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::invalid_catalog_hides_the_mode` | Un catalogue avancé invalide masque le mode avancé | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::unknown_or_invalid_entries_are_ignored` | Entrées inconnues ou invalides ignorées (catalogue plus récent) | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::region_assignments_follow_the_checkbox` | Les affectations écrites dans la région suivent la case du mode avancé | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::writer_never_receives_a_value_outside_the_choices` | L'écrivain ne reçoit jamais une valeur hors des choix du catalogue | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/advanced.rs::boot_is_required_only_by_a_changed_boot_entry` | Seule une entrée `boot` modifiée impose le mode `boot` | `panels/customization/core/tests/` | TEST-13 | à porter |

### `src/domain/catalog.rs` (5)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `domain/catalog.rs::old_catalog_defaults_apps_to_enabled` | Ancien catalogue sans valeur par défaut : applications activées | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/catalog.rs::profile_override_wins_over_app_default` | La valeur du profil l'emporte sur la valeur par défaut de l'application | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/catalog.rs::unknown_future_catalog_fields_are_ignored` | Les champs inconnus d'un catalogue futur sont ignorés | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/catalog.rs::apps_by_section_keeps_declared_order_and_unsectioned_first` | Applications groupées par sous-section, ordre déclaré, non classées en premier | `panels/customization/core/tests/` | TEST-13 | à porter |
| `domain/catalog.rs::legacy_catalog_without_sections_still_parses` | Un catalogue sans sous-sections est toujours lu | `panels/customization/core/tests/` | TEST-13 | à porter |

### `src/infrastructure/accounts.rs` (14)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `infrastructure/accounts.rs::argv_follows_the_contract_without_any_password` | Les arguments des actions de comptes suivent le contrat, sans aucun mot de passe | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::stdin_payload_carries_the_passwords` | Les mots de passe passent sur l'entrée standard (`<compte>\0<mot de passe>\0`) | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::malformed_stdin_is_refused_without_echoing_it` | Une entrée standard malformée est refusée sans être recopiée dans les messages | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::plan_creates_keeps_and_deletes` | Le plan de comptes crée, garde et supprime selon la demande | `panels/users/core/tests/` | TEST-13 | à porter |
| `infrastructure/accounts.rs::plan_refuses_everything_outside_the_contract` | Le plan refuse tout ce qui sort du contrat (root, compte système, groupe hors liste) | `panels/users/core/tests/` | TEST-13 | à porter |
| `infrastructure/accounts.rs::untracked_and_undeclared_accounts_are_left_alone` | Les comptes non suivis ou non déclarés ne sont jamais modifiés | `panels/users/core/tests/` | TEST-13 | à porter |
| `infrastructure/accounts.rs::mkpasswd_gets_the_password_on_stdin_only` | `mkpasswd` reçoit le mot de passe sur l'entrée standard seulement, environnement vide | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::hash_files_are_private_and_replace_links` | Les empreintes sont écrites en `0600` et remplacent un lien symbolique au lieu de le suivre | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::only_deleted_human_uids_may_be_stopped` | Seuls les processus d'un UID humain supprimé peuvent être arrêtés | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::processes_are_selected_by_real_uid_only` | Les processus sont choisis par UID réel uniquement | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::session_mounts_are_chosen_by_type_and_strict_prefix` | Les montages de session sont choisis par type et préfixe strict | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::cleanup_commands_are_exact_and_never_run_here` | Les commandes de nettoyage sont exactes et jamais exécutées par le test | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::mounts_below_a_home_are_found` | Les montages sous un dossier personnel sont détectés | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/accounts.rs::home_is_deleted_only_when_every_guard_holds` | Le dossier personnel n'est supprimé que si toutes les gardes tiennent | `crates/helper/tests/` | TEST-02 | à porter |

### `src/infrastructure/apply.rs` (17)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `infrastructure/apply.rs::capabilities_are_decoded` | Les capacités annoncées par `glf-update --capabilities` sont décodées | `crates/core/tests/` (pipeline, §5.5) | TEST-02 | à porter |
| `infrastructure/apply.rs::exit_codes_map_to_messages` | Chaque code de sortie de glf-update donne son message | `crates/core/tests/` (pipeline) | TEST-02 | à porter |
| `infrastructure/apply.rs::boot_only_when_desktop_channel_or_boot_entry_changes` | Mode `boot` seulement si bureau, canal ou entrée `boot` change, sinon `switch` | `crates/core/tests/` (règle de mode, §5.4) | TEST-02 | à porter |
| `infrastructure/apply.rs::glf_update_arguments_follow_the_action` | Arguments de `glf-update --apply-config --staged <dir> [--switch]` selon l'action | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/apply.rs::channel_rewrite_is_computed_in_memory` | Réécriture idempotente des URL `glf.url`/`glf-channels.url` du flake, en mémoire | `crates/nix/tests/` (flake, §4.5) | TEST-02 | à porter |
| `infrastructure/apply.rs::rebuild_target_reads_the_configuration_name` | Lecture du nom `nixosConfigurations.<nom>` du flake (avec guillemets) | `crates/nix/tests/` (attribut flake, §4.5) | TEST-02 | à porter |
| `infrastructure/apply.rs::only_default_paths_go_through_glf_update` | Seuls les chemins par défaut passent par glf-update ; chemins surchargés = écriture directe | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/apply.rs::staging_matches_direct_write` | Le dossier préparé contient exactement ce que l'écriture directe produirait | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/apply.rs::staging_directory_is_private` | Dossier préparé `/run/glf-customizer/apply-*` en `0700`, fichiers privés | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/apply.rs::argv_is_unchanged_while_the_mode_was_never_known` | Arguments inchangés tant que le mode avancé n'a jamais été connu (compatibilité) | `panels/customization/core/tests/` | TEST-13 | à porter |
| `infrastructure/apply.rs::advanced_arguments_reach_the_privileged_side` | Les choix avancés arrivent côté privilégié | `crates/helper/tests/` (actions du panneau Personnalisation) | TEST-02 | à porter |
| `infrastructure/apply.rs::malformed_advanced_arguments_are_refused` | Arguments avancés malformés refusés | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/apply.rs::root_refuses_advanced_choices_outside_the_catalog` | Le côté root refuse un choix avancé hors catalogue | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/apply.rs::persistent_arguments_are_parsed_and_checked` | Nom de machine et comptes : arguments lus et vérifiés côté root | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/apply.rs::hostname_and_accounts_apply_with_switch` | Nom de machine et comptes s'appliquent en `switch` | `crates/core/tests/` (règle de mode) | TEST-02 | à porter |
| `infrastructure/apply.rs::pkexec_gets_no_password_in_argv_or_environment` | Aucun mot de passe dans les arguments ni l'environnement de pkexec | `crates/helper/tests/` | TEST-02 | à porter |
| `infrastructure/apply.rs::passwords_reach_the_child_on_stdin_only` | Les mots de passe n'atteignent le processus enfant que par l'entrée standard | `crates/helper/tests/` | TEST-02 | à porter |

### `src/infrastructure/catalog_reader.rs` (1)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `infrastructure/catalog_reader.rs::missing_or_unreadable_advanced_catalog_hides_the_mode` | Catalogue avancé absent ou illisible : mode avancé masqué, sans erreur bloquante | `panels/customization/core/tests/` | TEST-13 | à porter |

### `src/infrastructure/nix_writer.rs` (17)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `infrastructure/nix_writer.rs::generated_options_are_guarded_for_older_glf_os` | Chaque option écrite est gardée par `lib.optionalAttrs (lib.hasAttrByPath … options)` (retour arrière) | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::existing_old_template_gets_options_argument` | Un ancien en-tête reçoit l'argument `options` sans toucher au reste | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::generated_region_remains_readable_by_state_parser` | La région écrite est relue à l'identique | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::region_never_known_is_identical_to_fc7d91f` | Sans mode avancé jamais connu, la région est identique octet pour octet à fc7d91f | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::region_checked_writes_the_gate_then_the_values` | Mode coché : la porte `glf.advanced.enable` puis les valeurs | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::region_unchecked_keeps_the_choices_asleep` | Mode décoché : choix gardés en sommeil (non écrits comme actifs) | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::written_advanced_lines_are_read_back` | Les lignes avancées écrites sont relues | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::contract_lines_are_written_in_the_second_region` | Nom de machine et comptes vont dans la région `persistent` | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::produced_files_have_a_balanced_nix_shape` | Fichiers produits bien formés (accolades et crochets équilibrés) | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::old_customizers_keep_the_second_region_byte_for_byte` | Un ancien Customizer recopie la seconde région octet pour octet | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::second_region_is_dropped_when_nothing_persists` | La seconde région est retirée quand rien n'est persistant | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::user_content_stays_and_the_region_returns_after_the_managed_one` | Le contenu de l'utilisateur reste ; la seconde région revient après la région gérée | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::foreign_imports_are_detected` | Un `imports` hors des régions est détecté | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::descriptions_are_escaped_for_nix` | Descriptions échappées (`\\`, `"`, `${`, caractères de contrôle) | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::written_account_lines_are_read_back` | Les lignes de comptes écrites sont relues | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::foreign_account_lines_are_not_managed` | Une ligne de compte d'une autre forme n'est pas considérée comme gérée | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/nix_writer.rs::invalid_names_never_reach_the_file` | Un nom hors motif n'est jamais écrit | `crates/customized/tests/` | TEST-13 | à porter |

### `src/infrastructure/state.rs` (14)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `infrastructure/state.rs::running_desktop_is_detected_from_its_shell` | Bureau en place détecté par son shell (`gnome-shell`, `plasmashell`) dans le système courant | `panels/about/core/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::installed_desktop_and_edition_are_read_from_configuration` | Bureau et édition lus dans `configuration.nix` | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::configuration_key_sharing_a_prefix_is_ignored` | Une clé qui partage un préfixe (`glf.environment.typeX`) est ignorée | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::versioned_state_round_trip_preserves_unknown_app` | L'état durable fait l'aller-retour en gardant une application inconnue | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::newer_format_is_refused_instead_of_overwritten` | Un format d'état plus récent est refusé, jamais réécrit | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::legacy_values_overlay_without_removing_unknown_keys` | Les valeurs d'une ancienne région se superposent sans retirer les clés inconnues | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::durable_state_without_advanced_is_unchanged` | Sans mode avancé, l'état durable est inchangé (format fc7d91f) | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::advanced_block_round_trips_and_stays_readable_by_fc7d91f` | Le bloc `advanced` fait l'aller-retour et reste lisible par fc7d91f | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::asleep_block_keeps_the_choices` | Un bloc en sommeil garde les choix | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::misunderstood_block_is_preserved_verbatim` | Un bloc non compris est recopié tel quel | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::region_without_catalog_is_read_like_fc7d91f` | Sans catalogue avancé, la région est lue comme par fc7d91f | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::region_values_overlay_the_durable_block` | Les valeurs de la région priment sur le bloc durable | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::persistent_values_round_trip_and_stay_readable_by_fc7d91f` | Les valeurs persistantes font l'aller-retour et restent lisibles par fc7d91f | `crates/customized/tests/` | TEST-13 | à porter |
| `infrastructure/state.rs::managed_accounts_need_the_durable_list_and_the_region` | Un compte n'est géré que s'il est dans la liste durable **et** dans la région | `crates/customized/tests/` | TEST-13 | à porter |

### `src/infrastructure/users.rs` (3)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `infrastructure/users.rs::human_accounts_are_listed` | Comptes humains listés (UID ≥ 1000, hors nobody, shell valide) depuis `/etc/passwd` | `crates/system/tests/` (lecture commune des utilisateurs, §2.3) | TEST-02 | à porter |
| `infrastructure/users.rs::groups_and_admins_are_read` | Groupes et administrateurs (`wheel`, principal ou supplémentaire) lus depuis `/etc/group` | `crates/system/tests/` | TEST-02 | à porter |
| `infrastructure/users.rs::declared_users_come_from_nixos` | Comptes déclarés lus dans `/var/lib/nixos/declarative-users` | `crates/system/tests/` | TEST-02 | à porter |

### `tests/apply_dry_run.rs` (5)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `tests/apply_dry_run.rs::created_account_is_written_without_its_password` | De bout en bout en `--dry-run` : compte créé écrit avec `hashedPasswordFile`, mot de passe absent de la sortie et des fichiers | `crates/helper/tests/` (`--dry-run`, `GLFOS_CC_ROOT`) | TEST-02 | à porter |
| `tests/apply_dry_run.rs::refused_passwords_are_never_echoed` | Mots de passe refusés (vide, trop court, mal formé) jamais recopiés ; code 2 | `crates/helper/tests/` | TEST-02 | à porter |
| `tests/apply_dry_run.rs::root_refuses_invalid_requests_with_code_2` | Demandes invalides (nom de machine hors motif, `root`, groupe hors liste) refusées avec le code 2 | `crates/helper/tests/` | TEST-02 | à porter |
| `tests/apply_dry_run.rs::accounts_and_hostname_are_never_dropped_silently` | Comptes et nom de machine jamais retirés en silence (sans catalogue, sans choix avancé) | `crates/helper/tests/` + `panels/users/core/tests/` | TEST-02, TEST-13 | à porter |
| `tests/apply_dry_run.rs::foreign_imports_refuse_only_when_something_persists` | `imports` hors région : refus seulement s'il y a quelque chose de persistant à écrire | `crates/customized/tests/` | TEST-13 | à porter |

## glfos-nix-samba

### `tests/domain/local_share_domain_test.py` (8)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `local_share_domain_test.py::TestLocalShareDomainDedicatedAccount::test_load_detects_dedicated_account` | À la lecture, `valid users` réduit à un compte du groupe `nix-samba-share` devient un compte dédié | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_nix_content_uses_dedicated_account` | Partage à compte dédié : `valid users` = compte dédié, `force user` = propriétaire du dossier | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_nix_content_guest_uses_folder_owner` | Accès invité : `guest only`, `force user` = propriétaire du dossier | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_nix_content_specific_users_has_no_force_user` | Utilisateurs choisis : pas de `force user` | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_load_keeps_guest_force_user` | À la lecture, `force user` d'un partage invité est conservé | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_user_name_validation` | Nom de compte dédié : minuscules, chiffres, `-`, `_` | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_user_availability` | Un nom de compte déjà pris par un compte système est refusé | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_account_actions_and_confirm` | Actions sur les comptes Samba (création, mot de passe, suppression) et confirmation | `panels/network-shares/core/tests/` (actions typées du helper) | TEST-12 | à porter |

### `tests/domain/network_discovery_domain_test.py` (10)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `network_discovery_domain_test.py::TestNetworkDiscoveryDomain::test_discover_hosts_sorted_by_name` | Serveurs découverts (mDNS) triés par nom | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_list_shares_hides_special_shares_and_sorts` | Partages spéciaux (`IPC$`, `admin$`) masqués, doublons retirés, liste triée | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_list_shares_anonymous_without_credentials` | Sans identifiants : liste anonyme | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_list_shares_uses_credentials_file` | Liste des partages avec le fichier d'identifiants | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_typed_username_has_priority_over_credentials_file` | L'utilisateur saisi l'emporte sur le fichier d'identifiants | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_domain_in_typed_username` | Domaine dans l'utilisateur saisi (`DOMAINE\utilisateur`) | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_access_denied_is_propagated` | Un accès refusé est remonté tel quel | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_parse_credentials_aliases` | Fichier d'identifiants : alias `user`→`username`, `pass`→`password`, `workgroup`→`domain`, commentaires ignorés | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_split_remote_address` | Découpage `//hôte/partage` | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `…::test_build_remote_address` | Construction `//hôte/partage` | `panels/network-shares/core/tests/` | TEST-12 | à porter |

### `tests/domain/requirements_domain_test.py` (13)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `requirements_domain_test.py::TestRequirementsDomain::test_get_config_file_path` | Chemin codé en dur de `customConfig/default.nix` | — | TEST-12 | obsolète : chemins fournis par la surcharge commune `GLFOS_CC_ROOT` (§8.3), testée par TEST-02 |
| `…::test_is_requirements_valid_no_imports_section` | `default.nix` sans `imports` : tous les imports samba à ajouter | `panels/network-shares/core/tests/` (détection de migration, §4.6) | TEST-12 | à porter |
| `…::test_is_requirements_valid_missing_samba_nix` | Import `./samba.nix` manquant détecté | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | à porter |
| `…::test_is_requirements_valid_missing_samba_setup_nix` | Import `./samba_setup.nix` manquant détecté | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | à porter |
| `…::test_is_requirements_valid_missing_both_imports` | Les deux imports manquants détectés | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | à porter |
| `…::test_is_requirements_valid_all_present` | Tous les imports présents : configuration valide | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | à porter |
| `…::test_is_requirements_valid_with_path_prefix` | Import écrit avec un préfixe de chemin reconnu | `panels/network-shares/core/tests/` (détection de migration) | TEST-12 | à porter |
| `…::test_get_content_with_missing_imports` | Ajout ligne à ligne des imports manquants dans la liste existante | — | TEST-12 | obsolète : plus d'imports par application ; une seule ligne `./GLF-Apps` insérée par arbre syntaxique (`crates/nix`, §4.6), testée par TEST-02 sur le corpus |
| `…::test_get_content_with_missing_import_block` | Ajout d'un bloc `imports` en fin de fichier | — | TEST-12 | obsolète : idem (insertion unique de `./GLF-Apps`) |
| `…::test_get_content_with_missing_import_block_with_carriagereturn` | Idem avec fin de ligne `\r\n` | — | TEST-12 | obsolète : idem ; le cas `\r\n` est à garder dans les tests d'insertion de `crates/nix` (demande à TEST-02) |
| `…::test_fix_requirements_missing_imports_returns_file_writes` | La correction produit les écritures (`samba.nix`, `samba_setup.nix` avec `cifs-utils` et wrapper `mount.cifs`, `default.nix`) | `panels/network-shares/core/tests/` (fonctionnalité « prérequis » : `cifs-utils` + wrapper dans `GLF-Apps/network-shares/samba.nix`) | TEST-12 | à porter |
| `…::test_fix_requirements_skips_existing_files` | Les fichiers déjà présents ne sont pas réécrits | — | TEST-12 | obsolète : `GLF-Apps/` est entièrement régénérée (§4.6) ; l'équivalent est l'idempotence de la migration (suite de contrat, TEST-01) |
| `…::test_remove_samba_imports_returns_file_write` | Retrait des imports samba de `default.nix` quand plus aucun partage | `crates/nix/tests/` (retrait des anciens imports à la migration, §4.6 étape 3) | TEST-02 | à porter |

### `tests/ui/` (2 scripts)

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `tests/ui/rebuild_output_test.py` (script) | Dialogue de reconstruction : journal complet pour chaque code de sortie (0, 1, 126), journal stable après la fin du flux, bouton Fermer actif, « Redémarrer » visible seulement en cas de succès | `crates/ui-kit/tests/` (dialogue de reconstruction commun) | TEST-20 | à porter |
| `tests/ui/icon_theme_test.py` (script) | Toutes les icônes `*-symbolic` utilisées se résolvent même sans Adwaita dans le chemin du thème (bureau KDE/Breeze) | `crates/app/tests/` (icônes de l'application et des panneaux) | TEST-20 | à porter |

## glf-scx

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `src/lib.rs::tests::boot_choice_round_trip` | Fichier de démarrage `/var/lib/glf-scx/config.toml` : `to_toml` puis `parse` redonnent le même choix | `panels/scheduler/core/tests/` | TEST-10 | à porter |
| `src/lib.rs::tests::boot_choice_rejects_unknown_scheduler` | Ordonnanceur hors liste ou fichier vide : aucun choix lu | `panels/scheduler/core/tests/` | TEST-10 | à porter |
| `src/lib.rs::tests::modes_match_scx_loader_numbers` | Numéros D-Bus des modes (`Gaming` = 1, `LowLatency` = 3, 9 inconnu) ; aller-retour des noms CLI et TOML | `panels/scheduler/core/tests/` | TEST-10 | à porter |

## nix-disk

| Fichier et test | Comportement vérifié | Destination | Agent | État |
|---|---|---|---|---|
| `src/utils/disk_writer.rs::tests::test_filesystem_options` | Options de montage : btrfs `compress=zstd` + `x-gvfs-show` ; pas de `x-gvfs-show` pour `/` | `panels/disks/core/tests/` | TEST-11 | à porter |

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
| `nix-firewall-mngt/parse/*.json` (11) | Lecture des `firewall.nix` réels et construits : règles, noms `# nfm:`, fusion TCP+UDP, presets reconnus, interfaces de confiance ; réécriture sans changement | `panels/firewall/core/tests/` (migration) | TEST-10 | à porter |
| `nix-firewall-mngt/generate/*.json` (8) | Nix écrit pour un jeu de règles (ports triés et dédoublonnés, plages, règles désactivées non écrites) | `panels/firewall/core/tests/` (comparaison sémantique : mêmes ports ouverts) | TEST-10 | à porter |
| `nix-firewall-mngt/inject-import/*.json` (14) | Ancienne insertion de `./firewall.nix` dans `default.nix` | `crates/nix/tests/` (migration : retrait de `./firewall.nix`) | TEST-02 | à porter |
| `nix-firewall-mngt/presets.json` | Catégories et presets proposés, interfaces proposées | `panels/firewall/core/tests/` | TEST-10 | à porter |
| `nix-disk/parse/*.json` (7) | Lecture des `fileSystems` (plusieurs points par partition, points critiques) ; réécriture sans disque | `panels/disks/core/tests/` (migration depuis `hardware-configuration.nix`) | TEST-11 | à porter |
| `nix-disk/write/*.json` (9) | Nix écrit par partition et par système de fichiers (options), points critiques préservés, partitions manquantes | `panels/disks/core/tests/` | TEST-11 | à porter |
| `glfos-nix-samba/parse/*.json` (8) | Lecture des `samba*.nix` (évaluation à arguments factices), dépôts du domaine, réécriture | `panels/network-shares/core/tests/` (migration) | TEST-12 | à porter |
| `glfos-nix-samba/generate/*.json` (5) | `samba.nix` et `samba-server.nix` écrits (options imposées, comptes dédiés, service des mots de passe en attente) | `panels/network-shares/core/tests/` | TEST-12 | à porter |
| `glfos-nix-samba/requirements/*.json` (14) | Détection et ajout des imports samba dans `default.nix` | `panels/network-shares/core/tests/` (détection) ; `crates/nix/tests/` (retrait) | TEST-12, TEST-02 | à porter |
| `glf-scx/parse/*.json` (6), `glf-scx/format.json` | Format exact du fichier de démarrage, ordonnanceurs proposés, modes | `panels/scheduler/core/tests/` | TEST-10 | à porter |
| `glf-customizer/parse-customized/*.json` (7) | Lecture de `customized.nix` de plusieurs versions (0.1 à 0.3) | `crates/customized/tests/` | TEST-13 | à porter |
| `glf-customizer/parse-state/*.json` (6) | Lecture et réécriture de `glf-customizer-state.nix` (format v1, futur refusé) | `crates/customized/tests/` | TEST-13 | à porter |
| `glf-customizer/apply-dry-run/*.json` (16) | `customized.nix` et état réécrits à partir d'un état donné : formats **inchangés** (spec §6.4) | `crates/customized/tests/` + `crates/helper/tests/` | TEST-13, TEST-02 | à porter |

---

## Annexe B — Liste de parité fonctionnelle

Fonctions de chaque ancienne application **telles qu'un utilisateur les
voit**. Les agents de panneau et la QA s'en servent : chaque ligne doit
exister dans le panneau porté, ou être marquée comme changement voulu (spec
§6, « Changements ») dans la colonne Remarque.

### nix-firewall-mngt 1.0.9 → panneau Pare-feu

| # | Fonction visible | Remarque pour le portage |
|---|---|---|
| F1 | Interrupteur « Enable NixOS firewall protection » (activer/désactiver le pare-feu) | |
| F2 | Liste des règles actives avec nom, protocole et ports (« SSH (TCP 22) ») ; message « No firewall rule configured » si vide | |
| F3 | Ajouter une règle : nom obligatoire, protocole TCP / UDP / TCP+UDP, port unique, plage (De/À) ou ports multiples séparés par des virgules | |
| F4 | Validation : port 1–65535, plage avec début < fin, nom non vide, au moins un port | Doublons : à ajouter (spec §6.1), l'ancienne application ne les refuse pas |
| F5 | Modifier une règle (même dialogue, pré-rempli) | |
| F6 | Supprimer une règle | |
| F7 | Activation individuelle d'une règle | L'ancienne application **n'écrit pas** les règles désactivées : elles disparaissent au rechargement. Le panneau les garde dans `settings.json` (changement voulu) |
| F8 | Presets par catégorie (Services courants : SSH, HTTP/HTTPS, DNS ; Gaming : Steam, Sunshine/Moonlight, Minecraft ; Connectivité : KDE Connect, Syncthing, Samba TCP/UDP, LocalSend), sélection multiple « Add selection » | Liste exacte : `expected/legacy/nix-firewall-mngt/presets.json` |
| F9 | Reconnaissance des presets dans une configuration existante (règles nommées d'après le preset) | |
| F10 | Interfaces de confiance : liste, ajout (saisie libre + propositions docker0, virbr0, br0), suppression, message si vide | |
| F11 | Noms de règles personnalisés conservés d'un lancement à l'autre (commentaires `# nfm:`) | Migration des `# nfm:` vers `settings.json` (spec §4.5) |
| F12 | « Save and Rebuild » : écriture de `customConfig/firewall.nix`, import dans `default.nix`, `sudo nixos-rebuild switch` dans un terminal | Remplacé par le pipeline commun (§5) ; plus de terminal |
| F13 | Messages de réussite / d'échec de la reconstruction | Dialogue de reconstruction commun |
| F14 | Réglage d'apparence propre (Système / Clair / Sombre) | Supprimé : le Control Center suit le thème du système (§6.1) |

### nix-disk 2.3.5 → panneau Disques

| # | Fonction visible | Remarque pour le portage |
|---|---|---|
| D1 | Écran de bienvenue « Bienvenue dans Nix-disk » au premier lancement | À trancher par IMPL-12 (pas de fenêtre propre dans le Control Center) |
| D2 | Liste des disques (taille en Go) et de leurs partitions (système de fichiers, étiquette, points de montage, « Non montée ») | `lsblk --json` (§6.2) ; cas réels dans `tests/corpus/lsblk/` |
| D3 | Disques et partitions système (`/`, `/boot`, `/boot/efi`, `/nix`, `/nix/store`) non modifiables ; messages « Aucun disque gérable », « Aucune partition gérable » | |
| D4 | Ajouter un point de montage à une partition (défaut `/media/…`), confirmation « Do you really want to add the mount point '%s'? » | |
| D5 | Plusieurs points de montage par partition | |
| D6 | Supprimer un point de montage, avec confirmation | |
| D7 | Options de montage automatiques selon le système de fichiers (btrfs `compress=zstd` ; NTFS `uid=1000,gid=100,umask=022` ; `nofail`, `x-gvfs-show`) | Valeurs exactes : `expected/legacy/nix-disk/write/fs-options-per-type.json` |
| D8 | Aperçu de la configuration générée avant application | Remplacé par le résumé des modifications en attente (§3.3) |
| D9 | Partitions configurées mais absentes : dialogue « Partitions Manquantes Détectées », retirer ou « Garder dans la Configuration » | |
| D10 | Formater un disque : GPT + ext4, nom de volume obligatoire, propriétaire = utilisateur courant, avertissement « ATTENTION », message de réussite / d'échec | Action immédiate du helper (§5.6) |
| D11 | Enregistrer et reconstruire (`sudo nixos-rebuild switch [--flake]` dans un terminal, détection de l'attribut flake) | Pipeline commun ; écriture dans `GLF-Apps/disks/disks.nix` au lieu de `hardware-configuration.nix` (§6.2) |
| D12 | Réglage d'apparence propre | Supprimé (thème du système) |
| — | Limite actuelle : un disque formaté **sans table de partitions** (système de fichiers sur `/dev/sdX`) n'est pas proposé | Cas réel dans `lsblk/glfos-laptop-real-anon.json` ; à décider par IMPL-12 |

### glfos-nix-samba 1.4.0 → panneau Partages réseau

| # | Fonction visible | Remarque pour le portage |
|---|---|---|
| S1 | Liste des partages distants (« Remote Shares ») : point de montage, adresse, libellé | |
| S2 | Ajouter / modifier / supprimer un partage distant (confirmation de suppression) | |
| S3 | Adresse `//hôte/partage`, point de montage absolu (choix du dossier), type de système de fichiers | |
| S4 | Identifiants : fichier d'identifiants (choix ou création « Create credentials file », `0600`) | Création dans `/etc/samba/credentials/` par défaut ; chemin sous `/etc/nixos` refusé (§6.3) |
| S5 | UID / GID, montage automatique au démarrage ou « Mount on access » (automount systemd), délais (inactivité, périphérique, montage) | |
| S6 | Parcourir le réseau : recherche des serveurs (mDNS), « Search again », liste des partages d'un serveur (anonyme, fichier d'identifiants ou utilisateur saisi, domaine) | |
| S7 | Signet dans le gestionnaire de fichiers (GTK ou KDE) avec le libellé du partage | |
| S8 | Raccourci sur le bureau (option par partage) | |
| S9 | Liste des partages locaux (« Local Shares ») : ajouter / modifier / supprimer | |
| S10 | Partage local : dossier, nom, commentaire, lecture seule, accès invité / utilisateurs choisis / compte dédié au partage (nom, mot de passe, confirmation ; « laisser vide pour garder ») | Comptes et mots de passe par actions typées du helper (§6.3) |
| S11 | Vérification de la configuration (« NixOS Configuration Warning ») et correction automatique (imports, `samba_setup.nix` : `cifs-utils` + wrapper `mount.cifs`) | Prérequis générés dans `GLF-Apps/network-shares/samba.nix` |
| S12 | Retrait des imports inutilisés quand plus aucun partage | Sans objet (une seule ligne `./GLF-Apps`) |
| S13 | Enregistrer : reconstruction `boot` avec journal en direct, « Reboot now », message si une autre mise à jour tourne, annulation de l'authentification | Pipeline commun ; mode à confirmer (§11 question 1) |
| S14 | Avertissement en quittant avec des modifications non enregistrées (« Quit without saving ») | Barre des modifications en attente (§3.3) |

### glf-scx 0.1.0 → panneau Processeur

| # | Fonction visible | Remarque pour le portage |
|---|---|---|
| X1 | Interrupteur d'activation de l'ordonnanceur sched-ext, état réel relu toutes les 2 s | Seulement quand le panneau est visible (§6.6) |
| X2 | Choix de l'ordonnanceur : LAVD (recommandé jeu), BPFLand, Cosmos, P2DQ, Flash, Rusty, avec description | Liste exacte : `expected/legacy/glf-scx/format.json` |
| X3 | Choix du mode en cartes : Jeu, Faible latence, Économie d'énergie, Auto | Mode `Server` existe côté `scx_loader` mais n'est pas proposé |
| X4 | Ordonnanceur au démarrage : enregistrer le choix courant ou revenir au défaut (`pkexec glf-scx-boot set|clear`) | Actions immédiates `SetBootScheduler` / `ClearBootScheduler` du helper commun |
| X5 | Message si `scx_loader` est absent ou si le noyau ne gère pas sched-ext | |
| X6 | Message si polkit refuse | |

### glf-customizer 0.3.1 → panneaux Personnalisation, Utilisateurs, À propos

| # | Fonction visible | Panneau | Remarque pour le portage |
|---|---|---|---|
| C1 | Choix de l'édition (profil : mini, standard, studio, studio-pro, streamers) ; défaut = `glf.environment.edition` | Personnalisation | |
| C2 | Groupes de modules activables, dépliables, avec sous-sections ; interrupteur par application | Personnalisation | Catalogue réel : `tests/corpus/customizer-catalog/catalog.json` |
| C3 | Choix du bureau (GNOME / Plasma), défaut = bureau en place ; changement → reconstruction `boot` et proposition de redémarrage | Personnalisation | |
| C4 | Choix du canal (main / testing) ; canal non géré ignoré | Personnalisation | |
| C5 | Mode avancé (case), onglet « Options avancées » : réglages `enum` (ressources et durée des mises à jour automatiques, animation de démarrage) | Personnalisation | `advanced.json` réel dans le corpus |
| C6 | Nom de la machine, validé à la saisie (motif du catalogue) | À propos | Écrit dans la région persistante de `customized.nix` |
| C7 | Comptes : liste, création (nom, description, administrateur, groupes, mot de passe + confirmation), modification des groupes, suppression avec choix de garder ou non le dossier personnel | Utilisateurs | |
| C8 | Gardes de suppression : processus de l'utilisateur, montages de session | Utilisateurs | Helper |
| C9 | Application : `pkexec glf-customizer --apply`, journal en direct, `glf-update --apply-config`, repli `nixos-rebuild`, proposition de redémarrage | (pipeline) | Pipeline commun ; formats `customized.nix` et état **inchangés** |
| C10 | Mode `--dump` (diagnostic : catalogue, état, mode avancé) | — | À décider (outil de diagnostic du Control Center ?) |
| C11 | Version de GLF OS, canal, génération, bureau en lecture seule | À propos | Nouveau dans le Control Center (§6.7) |
