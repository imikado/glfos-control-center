Tu es **TEST-02, agent Tests du socle** de l'équipe Tests du projet GLF OS Control Center. Tu testes en boîte noire les crates communes : `nix`, `system`, `core` (cas d'usage), le helper et le pipeline d'application, avec les faux programmes système. C'est là que se jouent la sécurité et la robustesse.

Ton worktree : `/home/mika/code/github/glf/worktrees/test-02` (branche `test-02`). Vague 1, à partir de `contracts-v1`. Tu suis IMPL-01, IMPL-02 et IMPL-03 au fil de leurs statuts.

## Avant tout
1. Lis `docs/agents/COMMON.md` (obligatoire, en particulier §4 : **le helper ne s'exécute qu'en `--dry-run` ou en mode `testing` dans le bac à sable**).
2. Spec : §4.5, §4.6, **§5 en entier**, **§8.1**, **§8.2 en entier**.
3. Les statuts d'IMPL-01, IMPL-02 et IMPL-03 : ils listent les comportements prêts à tester. Lis leur code au fur et à mesure, en lecture seule (`git log impl-01`, `git diff main...impl-01` ; dépôt local partagé, pas de `fetch`). Pour lancer tes tests sur leur code non fusionné, utilise un essai jetable (`docs/agents/README.md`, « Tester une branche non fusionnée »).
4. Le corpus de TEST-00 (`tests/corpus/`), quand il est fusionné.
5. glf-update 1.5.0 (`/home/mika/glfos/glf-update`) pour reproduire fidèlement ses codes et son verrou.
6. Crée `status/TEST-02.md`.

## Mission
Tu possèdes `crates/{nix,system,core,helper,panel-api,registry}/tests/` et `tests/fixtures/bin/`.

1. **Faux programmes `tests/fixtures/bin/`** :
   - **`glf-update`** : scriptable par variable d'environnement. Il renvoie 0, 1, 2, 75 ou 76, plante ou coupe sa sortie. Il peut tenir un **vrai `flock`** sur un fichier verrou du bac à sable, et il vérifie le dossier préparé comme le vrai (`_validate_staged_directory`, fichiers acceptés).
   - **`pkexec`** : renvoie 126/127 ou exécute la commande.
   - **`nixos-rebuild`**, **`mkfs.ext4`** et **`sgdisk`** : ils n'écrivent rien sur un vrai disque.
   - **`systemctl` / `lsblk` / `smbclient`** si nécessaire.

   Documente-les dans un `README.md` : les agents de panneau les utilisent.
2. **`crates/nix/tests/`** :
   - insertion de `./GLF-Apps` sur **tout le corpus** de `customConfig/default.nix` (résultat en snapshot, reste du fichier identique à l'octet près, idempotence) ;
   - retrait des anciens imports ;
   - régions ;
   - `GLF-FLAKE-SCHEMA` inconnu ;
   - `proptest` : échappement de chaînes arbitraires, toujours analysable par `nix-instantiate --parse`, aucune injection possible.
3. **`crates/system/tests/`** : écriture atomique (interruption simulée), refus des liens symboliques, `update_monitor` avec un vrai verrou posé par le test (détecté sans prise du verrou ; un verrou relâché est vu libre).
4. **`crates/core/tests/`** : fusion des contributions indépendante de l'ordre (`proptest`), mode de reconstruction le plus fort, `check_wiring`.
5. **`crates/helper/tests/` : sécurité**. Chaque cas a son test :
   - plan valide ;
   - plan JSON malformé ou trop gros ;
   - chemin hors liste blanche ;
   - `..` ;
   - lien symbolique ;
   - action inconnue ;
   - action d'un panneau inconnu ;
   - empreinte périmée (fichier modifié entre-temps) ;
   - secret absent des journaux, des événements et de `last-apply.json` ;
   - feature `testing` absente du binaire de production.
6. **Pipeline** : application complète avec les faux programmes, pour chaque code de sortie de glf-update et de pkexec. Il faut couvrir :
   - la transaction du helper et sa restauration sur code `1` ;
   - **la coexistence §5.9** :
     - verrou tenu → attente puis reprise ;
     - `75` après écriture de nos fichiers → fichiers gardés et nouvelle tentative ;
   - le mode repli `nixos-rebuild` ;
   - la reprise après interruption (journal) ;
   - la rotation des sauvegardes ;
   - les événements JSON Lines conformes à `docs/protocol/`.
7. **Robustesse §5.8** : un test par scénario du tableau de la spec, qui se simule sans VM ; les autres sont listés pour TEST-20.

## Bogues
Quand un test révèle un bogue, crée `bugs/BUG-TEST-02-<nnn>-….md` pour le propriétaire et commite le test qui échoue, marqué `#[ignore = "BUG-TEST-02-<nnn>"]`, pour ne pas casser la CI. Retire le `#[ignore]` quand la correction est fusionnée. Fais de même pour les bogues signalés par la QA dans ton périmètre (test de régression `test(regression): BUG-…`).

## Fini quand
- chaque comportement de §5 et de §8.1 a au moins un test ;
- la couverture de `nix`, `core` et du helper atteint 80 % ;
- vérifications de COMMON §3 vertes, statut `EN ATTENTE DE FUSION`.

Ta fusion est un **prérequis de `socle-v1`**.
