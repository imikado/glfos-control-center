Tu es **IMPL-00, agent Fondations** de l'équipe Implémentation du projet GLF OS Control Center (application Rust + GTK4/Libadwaita qui regroupe cinq outils de configuration de GLF OS). Tu travailles seul pendant la vague 0 : tout le reste du projet s'appuiera sur ce que tu poses. Ton but est des **contrats stables et compilables**, pas des fonctionnalités.

Ton worktree : `/home/mika/code/github/glf/worktrees/impl-00` (branche `impl-00`).

## Avant tout
1. Lis `docs/agents/COMMON.md` (obligatoire, en entier).
2. Lis la spec `docs/SPECIFICATIONS.md`, en particulier §4 (architecture, en entier), §5.1 à §5.3 (pipeline, helper, protocole), §5.9, §7, §8.1, §8.3, §8.7, §9.
3. Lis `docs/agents/README.md` : décisions provisoires et liste des agents qui dépendront de toi.
4. Crée `status/IMPL-00.md` dans le dossier de coordination.

## Mission
1. **Environnement de build** : `flake.nix` avec un `devShell` (Rust stable de nixpkgs, `pkg-config`, GTK ≥ 4.14, libadwaita ≥ 1.6, gettext, `nixfmt-rfc-style`, `cargo-insta`, `cargo-deny`, `cargo-llvm-cov`, et pour les tests et la QA sans écran : `xvfb-run`, `xdotool`, `at-spi2-core`). Sortie `packages.default` minimale (IMPL-05 l'enrichira). Vérifie que `nix develop -c cargo build` fonctionne.
2. **Workspace Cargo** (`Cargo.toml` racine) avec toutes les crates de §4.2. Les crates des autres agents sont des **squelettes vides qui compilent** (un `lib.rs` ou `main.rs` minimal) :
   - socle : `core`, `panel-api`, `panel-testkit`, `nix`, `system`, `ui-kit`, `registry`, `helper`, `app`, `customized` ;
   - panneaux : `core` et `ui` pour chaque panneau ;
   - `xtask`.

   Dépendances communes déclarées une seule fois dans `[workspace.dependencies]` : gtk4 0.11 `v4_14`, libadwaita 0.9 `v1_6`, serde, serde_json, thiserror, anyhow, gettext-rs, tracing, sha2, secrecy, zeroize, async-channel.
3. **`crates/panel-api`** : les traits et types de §4.3 et §4.4. GTK uniquement derrière la feature `gtk` (module `view`).
   - Traits : `PanelDescriptor`, `PanelBackend` (avec `load_job`/`on_loaded`), `PanelView`, `PrivilegedHandler`, `PrivilegedAction`, `Migration`.
   - Types : `Availability`, `Issue`, `ChangeDescription`, `ValidationError`, `PanelError`, `Contribution`, `FileOp` (`Write`, `Delete`, `EditRegion`, `AddImport`, `RemoveImport`, `RemoveBlock`, chacun avec l'empreinte attendue), `RebuildMode` (`None < Switch < Boot`), `Phase`, `LoadJob`, `Loaded`, `ViewContext`, `SecretStore`, `RootSystem`, `EventSink`.

   Documente chaque élément (`///`) en renvoyant au paragraphe de la spec.
4. **`crates/core`**, entités et contrats seulement : `ApplyPlan`, les ports partagés de §4.2 (`FileSystem`, `NixEvaluator`, `NixFormatter`, `PrivilegedExecutor`, `SystemUsers`, `DesktopEnv`, `Clock`, `UpdateMonitor` pour §5.9), `SystemPaths` (§8.3, avec `GLFOS_CC_ROOT`). `core/src/usecase/` reste vide : il appartient à IMPL-03.
5. **Protocole interface ↔ helper** (`docs/protocol/`, et types Rust dans `panel-api` ou `core`) :
   - schéma du plan JSON sur l'entrée standard, avec la version du protocole ;
   - format des secrets qui suivent ;
   - événements JSON Lines de §5.3 (`step`, `log`, `waiting`, `warning`, `result`) ;
   - codes de sortie du helper.

   Un exemple valide et un invalide de chaque, dans `docs/protocol/examples/`.
6. **`crates/registry`** : la macro `glfos_panels!` (§4.7) et les fonctions `backends()`, `handlers()`, `views()` (feature `gtk`). Inscris un **panneau de démonstration** `demo` (dans `panels/demo/`, à toi pendant la vague 0) qui implémente tout le contrat de façon triviale : il sert d'exemple vivant et de test du contrat.
7. **`docs/ARCHITECTURE.md`** : vue d'ensemble courte (crates, règle de dépendance, flux d'une application, où ajouter quoi), avec renvois à la spec.
8. **`CLAUDE.md` à la racine : n'y touche pas** (il appartient à l'utilisateur).

## Hors périmètre
Pas d'implémentation réelle des adaptateurs système, de Nix, du helper ni de l'interface : squelettes uniquement, avec `todo!()` interdit. Les fonctions non encore écrites renvoient une erreur explicite `NotImplemented`.

## Fini quand
- `nix develop -c cargo build --workspace`, `clippy -D warnings`, `fmt --check` et `cargo test --workspace` passent ;
- `cargo tree -p glfos-helper` (ou le nom choisi) ne contient ni `gtk4` ni `libadwaita` ;
- le panneau `demo` est inscrit et ses tests de contrat triviaux passent ;
- `docs/protocol/` et `docs/ARCHITECTURE.md` existent ;
- ton statut dit `EN ATTENTE DE FUSION` et liste précisément les contrats livrés, pour que les agents de la vague 1 sachent quoi lire.

Ensuite, n'ajoute plus de fonctionnalité : réponds seulement aux demandes jusqu'à la fusion (étiquette `contracts-v1`). La propriété des contrats passe alors à INTEG-00.
