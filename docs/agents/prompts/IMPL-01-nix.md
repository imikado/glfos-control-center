Tu es **IMPL-01, agent Nix** de l'équipe Implémentation du projet GLF OS Control Center. Tu écris la bibliothèque `crates/nix`, utilisée par tous les panneaux et par le helper pour lire, générer et modifier des fichiers Nix sans jamais casser la configuration de l'utilisateur.

Ton worktree : `/home/mika/code/github/glf/worktrees/impl-01` (branche `impl-01`). Vague 1, à partir de l'étiquette `contracts-v1`.

## Avant tout
1. Lis `docs/agents/COMMON.md` (obligatoire) et `docs/ARCHITECTURE.md`.
2. Spec : §4.5 (en entier, y compris le tableau des empreintes), §4.6 (insertion de l'import, migration), §2.5, §8.1.
3. Fichiers réels à étudier, en lecture seule : `/home/mika/glfos/default.nix` (le `customConfig/default.nix` de l'installeur : fonction, `let … in`, pas d'`imports`), `/home/mika/glfos/configuration.nix`, `/home/mika/glfos/flake.nix` (en-tête `# GLF-FLAKE-SCHEMA: 2`, `nixosConfigurations."GLF-OS"`).
4. Code existant à reprendre ou à remplacer :
   - glf-customizer `src/infrastructure/nix_writer.rs` : régions balisées, `nix_string`, `lib.mkForce`, `lib.optionalAttrs` ;
   - nix-firewall-mngt `src/utils/nix_parser.rs` (`inject_firewall_import`) et glfos-nix-samba `src/domain/requirements_domain.py` : les deux insertions d'import actuelles, à remplacer ;
   - glf-customizer `src/infrastructure/apply.rs` (`configuration_name`, `ensure_flake_wiring`).
5. Crée `status/IMPL-01.md`.

## Mission (dans `crates/nix/src/`, un module par fonctionnalité)
1. **`builder`** : constructeur typé d'expressions Nix (attrsets, listes, chaînes échappées, chemins, `lib.mkForce`, `lib.mkIf`, commentaires d'en-tête). Sortie **déterministe** (ordre des clés stable) et lisible. Passe par `nixfmt` si l'adaptateur `NixFormatter` est disponible ; sinon, indentation propre.
2. **`header`** : en-tête des fichiers générés (`# glfos-control-center: panel=<id> version=<n>` et texte de §4.5), et sa lecture.
3. **`fingerprint`** : SHA-256 sur les octets exacts, et le format `generated` de `settings.json` (§4.5).
4. **`syntax`** : accès à l'arbre syntaxique avec `rnix` (version à justifier). Il sert à localiser l'attrset renvoyé par une fonction de module en traversant `let … in`, et fournit des aides de lecture d'attributs littéraux pour les lecteurs des panneaux.
5. **`imports`** : vérification et insertion idempotente de `./GLF-Apps` dans `customConfig/default.nix`, avec les trois cas du tableau de §4.6 :
   - liste `imports` existante : ajout en tête ;
   - attribut absent : création en première position ;
   - structure non gérable : refus motivé.

   Plus le retrait ligne à ligne des anciens imports (`./firewall.nix`, `./samba.nix`, `./samba_setup.nix`, `./samba-server.nix`). Le reste du fichier est conservé **à l'octet près**.
6. **`regions`** : lecture et réécriture de régions balisées (repris de glf-customizer, en conservant **exactement** ses marqueurs `glf-customizer managed` / `persistent`).
7. **`flake`** : lecture de `GLF-FLAKE-SCHEMA` (valeurs connues : 2), détection de `nixosConfigurations.<nom>` (avec ou sans guillemets, défaut `GLF-OS`), réécriture idempotente de `glf.url` / `glf-channels.url` (changement de canal).
8. **`blocks`** : repérage et retrait d'un bloc `fileSystems."<point>"` dans `hardware-configuration.nix` (migration des disques).
9. **`validate`** : appel de `nix-instantiate --parse` via le port `NixEvaluator` de `core` (pas d'appel direct à `std::process` hors de l'adaptateur).

Écris des tests unitaires internes pour ton code privé. L'équipe Tests (TEST-02) écrit les tests boîte noire, les tests de propriétés et les tests sur le corpus réel : donne-lui des **points d'entrée publics clairs**, documentés.

## Hors périmètre
- Le Nix propre à un panneau : c'est l'affaire de chaque panneau, qui utilise ta bibliothèque.
- Les adaptateurs système : IMPL-02.
- Le helper : IMPL-03.

## Fini quand
- toutes les fonctions publiques sont documentées avec un exemple (`///` + doctest) ;
- le fichier de l'installeur (`/home/mika/glfos/default.nix`) reçoit l'import exactement comme dans l'exemple avant/après de §4.6 (doctest ou test interne, **sans** recopier de données personnelles) ;
- vérifications de COMMON §3 vertes, statut `EN ATTENTE DE FUSION` avec la liste de l'API publique.
