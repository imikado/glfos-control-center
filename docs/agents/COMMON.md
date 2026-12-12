# Règles communes à tous les agents

Ce fichier s'applique à **tous** les agents (Implémentation, Tests, QA, Coordination). Lis-le en entier avant de commencer, puis relis-le à chaque reprise de session.

## 1. Projet et documents de référence

- Dépôt : `/home/mika/code/github/glf/glfos-control-center` (branche `main`).
- Spécification : `docs/SPECIFICATIONS.md`. **Elle fait foi.** Si ton travail s'en écarte, c'est un bogue ou une demande (§6 ci-dessous), jamais une initiative silencieuse.
- Décisions provisoires prises pour lancer le travail (questions ouvertes du §11 de la spec) : `docs/agents/README.md`, section « Décisions provisoires ».
- Anciennes applications, **en lecture seule** : `/home/mika/code/github/glf/apps/` (`glf-customizer`, `glfos-nix-samba`, `nix-disk`, `nix-firewall-mngt`, `glf-scx`). Tu ne les modifies jamais, tu ne les compiles pas dans leur dossier ; si tu dois les exécuter, copie-les d'abord dans ton dossier temporaire.
- Fichiers réels d'un système GLF OS, **en lecture seule** : `/home/mika/glfos/` (`configuration.nix`, `flake.nix`, `default.nix` = `customConfig/default.nix` de l'installeur, `glf-update` 1.5.0).
  - `configuration.nix` contient des empreintes de mots de passe (`hashedPassword`) : **ne les recopie jamais** dans le dépôt, un rapport ou un message. Tout fichier repris dans le corpus de tests est anonymisé (mots de passe, nom d'hôte, UUID, nom d'utilisateur).

## 2. Où tu travailles

- Chaque agent a **son propre worktree git et sa propre branche**, créés par `docs/agents/scripts/new-worktree.sh <ID>` :
  - worktree : `/home/mika/code/github/glf/worktrees/<id>` (ID en minuscules, ex. `impl-10`) ;
  - branche : `<id>` (ex. `impl-10`), partie de `main`.
- Tu ne travailles **que** dans ton worktree. Tu ne fais jamais de `checkout` d'une autre branche dans le dépôt principal ni dans le worktree d'un autre agent.
- Tu commites sur ta branche, souvent, par petits commits cohérents. Tu ne fusionnes rien dans `main` et tu ne pousses rien vers `origin` : c'est le rôle du coordinateur (INTEG-00).
- Au début de chaque session et quand `STATE.md` annonce une nouvelle étiquette sur `main` : `git fetch` n'est pas nécessaire (dépôt local partagé), fais `git rebase main` sur ta branche et résous les conflits dans **tes** fichiers.
- Lire le travail d'un autre agent avant fusion : `git log <branche>`, `git show <branche>:<chemin>`, `git diff main...<branche>`. En lecture seule.

## 3. Outils

- Rust et les dépendances système ne sont pas installés globalement : **toute commande de build passe par l'environnement Nix du dépôt** : `nix develop -c cargo build`, `nix develop -c cargo test`, etc. (créé par IMPL-00 dans `flake.nix`).
- Avant de déclarer un travail fini, dans ton worktree :
  ```
  nix develop -c cargo fmt --all --check
  nix develop -c cargo clippy --workspace --all-targets -- -D warnings
  nix develop -c cargo test --workspace
  nix develop -c cargo xtask check-architecture     # dès qu'il existe (IMPL-05)
  ```
- Dossier temporaire : `/tmp/claude-1000/glfos-cc/<id>/` (à créer). Jamais `/tmp` à la racine.

## 4. Sécurité du poste : interdits absolus

Ce poste est la machine personnelle de l'utilisateur, sous GLF OS. Aucun agent :
- n'exécute `pkexec`, `sudo`, `glf-update`, `nixos-rebuild`, `nix-collect-garbage`, `systemctl start/stop/restart`, ni le helper sans `--dry-run` ;
- n'écrit dans `/etc`, `/var`, `/run` (hors `/run/user/1000`), `/nix/var`, ni dans le `$HOME` de l'utilisateur hors du dépôt, des worktrees et de son dossier temporaire ;
- ne formate, ne monte ni ne démonte quoi que ce soit (`mkfs`, `sgdisk`, `parted`, `mount`…), même « pour tester » ;
- n'appelle `smbpasswd`, `useradd`, `passwd`, `mkpasswd` sur le vrai système ;
- n'envoie rien vers l'extérieur (pas de `git push`, pas de publication, pas d'appel réseau autre que le téléchargement de dépendances par Nix/Cargo).

Pour tout ce qui touche au système, on utilise le **bac à sable** prévu par la spec : `GLFOS_CC_ROOT=<dossier temporaire>` (arborescence `/etc/nixos`, `/var/lib`, `/run` simulée), helper en `--dry-run` ou compilé avec la feature `testing`, faux `glf-update` et faux `pkexec` de `tests/fixtures/bin/`. Si une vérification n'est possible que sur le vrai système, tu l'écris dans ton statut pour l'utilisateur au lieu de la faire.

## 5. Propriété des fichiers

Chaque chemin du dépôt a **un seul propriétaire**. Tu ne modifies que les chemins de ton agent (tableau ci-dessous). Pour tout autre chemin : demande (§6).

| Chemin | Propriétaire |
|---|---|
| `Cargo.toml` (racine), `flake.nix`, `crates/panel-api/`, `crates/core/src/entity/`, `crates/core/src/contract/`, `crates/registry/`, `docs/ARCHITECTURE.md`, `docs/protocol/` | IMPL-00, puis INTEG-00 après la vague 0 |
| `crates/nix/src/` | IMPL-01 |
| `crates/system/src/` | IMPL-02 |
| `crates/helper/src/`, `crates/core/src/usecase/`, `data/polkit/` | IMPL-03 |
| `crates/app/src/`, `crates/ui-kit/src/` | IMPL-04 |
| `xtask/`, `package.nix`, `.github/workflows/`, `deny.toml`, `po/POTFILES` et scripts de `po/`, `data/` (hors polkit), `tools/screenshots/` | IMPL-05 |
| `panels/firewall/{core,ui}/src/`, `panels/firewall/data/`, `panels/firewall/README.md` | IMPL-10 |
| `panels/scheduler/…` (mêmes sous-chemins) | IMPL-11 |
| `panels/disks/…` | IMPL-12 |
| `panels/network-shares/…` | IMPL-13 |
| `panels/customization/…`, `crates/customized/src/` | IMPL-14 |
| `panels/users/…`, `panels/about/…` | IMPL-15 |
| `po/*.po`, `docs/ADDING_A_PANEL.md`, `docs/USER_GUIDE.md`, `docs/integration-glfos.md` | IMPL-20 |
| `crates/{core,nix,system,helper,panel-api,registry}/tests/` | TEST-02 |
| `crates/customized/tests/`, `panels/{customization,users,about}/*/tests/` | TEST-13 |
| `panels/{firewall,scheduler}/*/tests/` | TEST-10 |
| `panels/disks/*/tests/` | TEST-11 |
| `panels/network-shares/*/tests/` | TEST-12 |
| `panels/demo/` | IMPL-00, puis INTEG-00 |
| `crates/panel-testkit/` | TEST-01 |
| `tests/corpus/`, `tools/legacy-harness/`, `docs/TEST_PARITY.md` | TEST-00 |
| `tests/fixtures/bin/` (faux `glf-update`, faux `pkexec`) | TEST-02 |
| `nix/tests/` (tests `nixosTest`), `crates/app/tests/`, `crates/ui-kit/tests/` (interface sans affichage) | TEST-20 |
| `Cargo.toml` d'une crate | son propriétaire ; l'équipe Tests peut y ajouter des `[dev-dependencies]` par demande |
| `Cargo.lock` | toute modification passe par le coordinateur au moment de la fusion ; n'y touche que via `cargo` lui-même |
| `docs/SPECIFICATIONS.md`, `docs/agents/`, `CLAUDE.md`, `docs/adr/` | l'utilisateur et INTEG-00 uniquement |

Précisions :
- **Inscription d'un panneau** : un agent de panneau peut commiter les lignes générées par `cargo xtask new-panel` dans le `Cargo.toml` racine (membres du workspace) et dans `crates/registry/` (une ligne `glfos_panels!`), et rien d'autre dans ces fichiers. INTEG-00 résout les conflits sur ces lignes à la fusion.
- **L'équipe QA ne possède aucun chemin du dépôt** : elle écrit seulement dans le dossier de coordination (§6).
- Les **tests unitaires internes** (`#[cfg(test)] mod tests` dans un fichier de `src/`) appartiennent au propriétaire du fichier : l'implémentation en écrit pour son code privé. L'équipe Tests écrit les tests **boîte noire** (dossiers `tests/`), la suite de contrat, le corpus, la parité et les tests de régression.
- **Snapshots `insta`** : ils appartiennent à l'équipe Tests. Si une modification volontaire change un Nix généré, l'implémenteur peut accepter le snapshot de **son** panneau (`cargo insta accept`) dans un commit séparé préfixé `test(snapshot):` qui explique pourquoi ; l'équipe Tests le relit.

## 6. Coordination : le dossier partagé

Les branches ne voient pas le travail des autres avant fusion. La coordination en temps réel passe donc par un dossier **hors git**, visible de tous :

```
/home/mika/code/github/glf/glfos-cc-coordination/
├── STATE.md               # état global : vague en cours, étiquettes, fusions (INTEG-00 seul)
├── status/<ID>.md         # ton statut (toi seul l'écris)
├── bugs/BUG-<ID>-<nnn>-<titre>.md     # un fichier par bogue, écrit par son auteur
├── requests/REQ-<ID>-<nnn>-<titre>.md # une demande à un autre propriétaire, écrite par son auteur
├── answers/ANS-<REQ>-<ID>.md          # réponse à une demande, écrite par le destinataire
└── artifacts/<ID>/        # captures, journaux, rapports produits par toi
```

Modèles : `docs/agents/templates/`. Règles :
- **Tu n'écris que tes propres fichiers** (préfixés par ton ID). Jamais un fichier d'un autre agent : tu réponds par un nouveau fichier.
- **Statut** : mets à jour `status/<ID>.md` au début, à chaque étape importante, quand tu es bloqué et à la fin (modèle `status.md`). Les autres le lisent pour savoir où tu en es.
- **Demande** (modifier un chemin qui n'est pas à toi, changer un contrat, ajouter un point d'accès pour les tests) : crée `requests/REQ-<toi>-<nnn>-….md` adressée au propriétaire (§5). Le destinataire répond dans `answers/`. Si la demande touche un contrat partagé (`panel-api`, `core/entity`, protocole UI ↔ helper), elle va à INTEG-00.
- **Bogue** : crée `bugs/BUG-<toi>-<nnn>-….md` (modèle `bug.md`) avec le propriétaire présumé. Cycle : QA ou Tests signale → l'équipe Tests écrit un test qui échoue (`test(regression): BUG-…`) → l'implémenteur corrige (`fix(<zone>): … (BUG-…)`) → l'auteur vérifie et ajoute en bas de **son** fichier « Vérifié corrigé sur <commit> ».
- **Consulter** : en début de session et toutes les grandes étapes, lis `STATE.md`, les statuts des agents dont tu dépends, `requests/` et `bugs/` qui te concernent (`grep -l "Destinataire : <ton ID>"` / `"Propriétaire présumé : <ton ID>"`).
- Tu n'attends pas sans rien faire : si tu es bloqué, note-le dans ton statut, avance sur une autre partie de ta mission, et si tout est bloqué, termine ta session avec un statut `BLOQUÉ` clair.

## 7. Conventions de code

- Rust édition 2021, style `rustfmt` par défaut, `clippy -D warnings`.
- Identifiants, noms de fichiers, chaînes d'interface (`msgid` gettext) **en anglais**. Commentaires de code et messages de commit **en français**, comme dans glf-customizer.
- Commits au format Conventional Commits : `feat(firewall): …`, `fix(helper): …`, `test(nix): …`, `refactor(…)`, `docs(…)`, `chore(…)`. Pied de commit : la ligne d'attribution habituelle de ton outil.
- Architecture : §4 de la spec, et en particulier :
  - deux crates par panneau (`core` sans GTK, `ui`) ;
  - un module par fonctionnalité dans chaque panneau (§4.8) ;
  - aucune E/S dans `domain/` ;
  - aucune dépendance d'un panneau vers un autre ;
  - le thread GTK n'est jamais bloqué.
- Pas de nouvelle dépendance Cargo sans le justifier dans le message de commit ; licence compatible GPL-3.0-or-later.
- Pas de `unwrap()`/`expect()` hors tests et hors invariants prouvés (commentaire obligatoire).
- Toute erreur de lecture d'un fichier système donne un état `Degraded`, jamais un état vide (§4.3 de la spec).

## 8. Fin de session

Avant de t'arrêter :
1. vérifications du §3 vertes (ou échecs expliqués dans ton statut) ;
2. `git diff --stat main...HEAD` : aucun fichier hors de ton périmètre ;
3. tout est commité sur ta branche ;
4. `status/<ID>.md` à jour : fait, reste à faire, bloquants, demandes en attente, ce que la prochaine session doit lire en premier.
