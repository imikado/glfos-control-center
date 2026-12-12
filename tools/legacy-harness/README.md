# Harnais de caractérisation des anciennes applications

Outil lancé **à la main** (il ne fait pas partie du workspace Cargo) qui
exécute le code des cinq anciennes applications sur le corpus
`tests/corpus/` et enregistre leurs résultats en JSON dans
`tests/corpus/expected/legacy/<application>/`. Ces résultats sont commités :
ils figent le comportement actuel, que les panneaux portés doivent reproduire
ou dont ils doivent s'écarter explicitement (spec §8.2, « Reprise des tests
existants » ; `docs/TEST_PARITY.md`).

```
tools/legacy-harness/run.sh                      # toutes les applications
tools/legacy-harness/run.sh nix-firewall-mngt nix-disk
```

## Principe

- Le code d'origine (`/home/mika/code/github/glf/apps/<application>`, ou
  `GLF_LEGACY_APPS`) n'est **jamais modifié ni compilé dans son dossier**, et
  jamais commité ici. `run.sh` en recopie les modules utiles dans
  `/tmp/claude-1000/glfos-cc/test-00/legacy/<application>/` (ou
  `GLF_HARNESS_TMP`) et l'y compile ou l'y exécute.
- Applications Rust : une crate jetable reçoit le `main.rs` du harnais et les
  modules recopiés tels quels (`models/`, `utils/`…). Seules des fonctions
  **publiques** de l'application sont appelées. Le `Cargo.lock` de chaque
  harnais est commité (point de départ : celui de l'application).
- Application Python : `harness.py` importe les modules recopiés. La seule
  interception est celle de la copie de secours que `NixFileApi` fait dans
  `/tmp` quand un fichier ne s'évalue pas (notée `backup_copy_intercepted`).
- Outils : `cargo`, `rustc`, `python3`, `nixfmt` viennent de `nix shell`
  (rien n'est installé globalement) ; `CARGO_HOME` et `CARGO_TARGET_DIR`
  sont dans le dossier temporaire. La validité syntaxique du Nix produit est
  vérifiée par `nix-instantiate --parse` (champs `*_parses`).
- Sortie déterministe : clés JSON triées, fichiers du corpus parcourus dans
  l'ordre alphabétique. Relancer le harnais sans changer le corpus ne doit
  produire aucun diff (`git status` propre) ; un diff signifie que
  l'application d'origine a changé (voir `_meta.json` : version et commit).

## Contenu

| Dossier | Application | Fonctions appelées |
|---|---|---|
| `nix-firewall-mngt/` | nix-firewall-mngt 1.0.9 | `parse_firewall_nix`, `generate_firewall_nix`, `inject_firewall_import`, `default_nix_has_firewall_import`, presets |
| `nix-disk/` | nix-disk 2.3.5 | `parse_nix_filesystems`, `get_nix_disks_config`, `find_missing_partitions` |
| `glfos-nix-samba/` | glfos-nix-samba | `NixFileApi.parse_config_file`, `RemoteShareRepository`, `LocalShareRepository`, `SambaFileApi`/`LocalSambaFileApi` (génération + `nixfmt`), `RequirementsDomain` |
| `glf-scx/` | glf-scx 0.1.0 | `BootChoice::parse`, `BootChoice::to_toml`, `Mode`, `SCHEDULERS` |
| `glf-customizer/` | glf-customizer | lecture de `customized.nix` et de l'état, réécriture à partir d'un état donné |

Entrées : les fichiers de `tests/corpus/<type>/` et les scénarios de
`tests/corpus/scenarios/<application>/*.json` (jeux de règles, listes de
disques, partages), décrits dans `tests/corpus/README.md`.

## Limites

- nix-disk `get_disks` lit `/proc/partitions` et appelle `lsblk`/`blkid` sur
  la vraie machine : non caractérisée ; les scénarios fournissent la liste de
  disques telle que l'interface la construit.
- Le comportement de l'interface GTK (validation des saisies, messages)
  n'est pas couvert : il est décrit dans la liste de parité fonctionnelle de
  `docs/TEST_PARITY.md`.
