# Travail multi-agents : plan d'orchestration

Ce dossier prépare la réalisation du GLF OS Control Center (`docs/SPECIFICATIONS.md`) par plusieurs agents Claude Code qui travaillent en parallèle. Il y a trois équipes, plus un coordinateur :

| Équipe | Rôle | Agents |
|---|---|---|
| **Coordination** | Fusionne dans `main` dans le bon ordre, garde `main` vert, arbitre les contrats, aiguille les bogues | INTEG-00 |
| **Implémentation** | Écrit le socle puis les panneaux, corrige les bogues | IMPL-00 à IMPL-05, IMPL-10 à IMPL-15, IMPL-20 |
| **Tests** | Écrit les tests boîte noire, la non-régression, le corpus, la parité, les tests de régression des bogues | TEST-00 à TEST-02, TEST-10 à TEST-13, TEST-20 |
| **QA** | Parcourt l'application à la recherche de bogues fonctionnels, graphiques et de robustesse | QA-01 à QA-03 |

Chaque agent lit d'abord `COMMON.md` (règles communes), puis son prompt dans `prompts/`.

## Comment les équipes évitent de se marcher dessus

- **Un worktree et une branche par agent** (`/home/mika/code/github/glf/worktrees/<id>`, branche `<id>`). Personne ne travaille dans le dossier d'un autre.
- **Un propriétaire par chemin du dépôt** (`COMMON.md` §5). Pour modifier un chemin qui n'est pas à soi, on fait une demande.
- **Seul INTEG-00 fusionne dans `main`**, après vérification du périmètre, des tests et du build. Les autres se rebasent sur les étiquettes qu'il pose.
- **Les contrats sont figés tôt** (`contracts-v1`) et ne changent ensuite que par INTEG-00 : les équipes codent et testent en parallèle contre la même interface.
- **Coordination hors git**, dans un dossier partagé où chacun n'écrit que ses propres fichiers : `/home/mika/code/github/glf/glfos-cc-coordination/` (`STATE.md`, `status/`, `bugs/`, `requests/`, `answers/`, `artifacts/`).

## Les vagues

```
Vague 0  INTEG-00 ─────────────────────────────────────────────────────────────▶ (toute la durée)
         IMPL-00 fondations ──▶ contracts-v1
         TEST-00 corpus + caractérisation ───────────────▶ corpus-v1 ────────▶ (parité, jusqu'à la fin)

Vague 1  (sur contracts-v1)
         IMPL-01 nix · IMPL-02 système · IMPL-03 helper · IMPL-04 interface · IMPL-05 outillage
         TEST-01 testkit + contrat · TEST-02 tests du socle
                                                         ──▶ socle-v1 (+ qa-ready-1)

Vague 2  (sur socle-v1)
   2a    IMPL-10 pare-feu · IMPL-11 processeur · TEST-10 · TEST-20 · QA-01..03 (sur qa-ready-N)
         ──▶ contrat validé par deux panneaux réels (jalon J1)
   2b    IMPL-12 disques · TEST-11
         IMPL-13 partages réseau · TEST-12
         IMPL-14 personnalisation · IMPL-15 utilisateurs + à propos · TEST-13

Vague 3  IMPL-20 transition (ADDING_A_PANEL.md possible dès socle-v1)
```

| Étiquette | Posée par INTEG-00 quand… | Débloque |
|---|---|---|
| `contracts-v1` | `impl-00` est fusionné (workspace, contrats, protocole, panneau `demo`) | vague 1 |
| `corpus-v1` | le corpus anonymisé et la caractérisation de firewall et disk sont fusionnés (`test-00`, partiel) | début du portage des panneaux |
| `socle-v1` | IMPL-01 à IMPL-05, TEST-01 et TEST-02 sont fusionnés, et `corpus-v1` est posé | vague 2 |
| `qa-ready-N` | `main` contient une version exécutable nouvelle (en `--demo` au minimum) | un nouveau passage de la QA |

**2a avant 2b** : c'est recommandé, pas obligatoire. Pare-feu et Processeur valident le contrat `panel-api` sur deux panneaux réels (l'un différé, l'autre immédiat). Si le contrat change, il y a moins de panneaux à adapter. Si tu préfères aller vite, lance 2a et 2b ensemble, en acceptant quelques reprises.

## Lancer un agent

Une seule fois, avant tout :

1. **Commiter sur `main`** la spec, `LICENSE` et `docs/agents/`. Les worktrees partent de `main` : les prompts doivent y être.
2. Créer le dossier de coordination :
   ```
   docs/agents/scripts/init-coordination.sh
   ```

Pour chaque agent (exemple avec IMPL-10) :

```
docs/agents/scripts/new-worktree.sh IMPL-10
cd /home/mika/code/github/glf/worktrees/impl-10
claude "$(cat docs/agents/prompts/IMPL-10-pare-feu.md)"
```

Pour INTEG-00, le prompt est `prompts/INTEG-00-coordinateur.md`, avec le worktree `integ-00`.

**Reprendre un agent** dont la session s'est arrêtée : relance la même commande dans le même worktree. L'agent relit `COMMON.md` et son `status/<ID>.md`, puis reprend où il en était.

**Ressources** : chaque worktree a son propre dossier `target/`, qui peut faire plusieurs Gio avec GTK. En vague 2, jusqu'à 13 agents travaillent en même temps. Si la machine ou ton quota ne suit pas, lance les binômes un par un (IMPL-1x avec son TEST-1x), dans l'ordre 2a puis 2b.

### Prompts par agent

| ID | Prompt | Vague | Dépend de |
|---|---|---|---|
| INTEG-00 | `INTEG-00-coordinateur.md` | 0 → fin | — |
| IMPL-00 | `IMPL-00-fondations.md` | 0 | — |
| TEST-00 | `TEST-00-corpus-caracterisation.md` | 0 → fin | — |
| IMPL-01 | `IMPL-01-nix.md` | 1 | `contracts-v1` |
| IMPL-02 | `IMPL-02-systeme.md` | 1 | `contracts-v1` |
| IMPL-03 | `IMPL-03-pipeline-helper.md` | 1 | `contracts-v1` ; utilise IMPL-01/02 au fil de leurs statuts |
| IMPL-04 | `IMPL-04-interface.md` | 1 | `contracts-v1` |
| IMPL-05 | `IMPL-05-outillage.md` | 1 | `contracts-v1` |
| TEST-01 | `TEST-01-testkit-contrat.md` | 1 | `contracts-v1` |
| TEST-02 | `TEST-02-socle.md` | 1 | `contracts-v1` ; suit IMPL-01/02/03 |
| IMPL-10 | `IMPL-10-pare-feu.md` (+ `IMPL-panel-GABARIT.md`) | 2a | `socle-v1` |
| IMPL-11 | `IMPL-11-processeur.md` (+ gabarit) | 2a | `socle-v1` |
| TEST-10 | `TEST-10-pare-feu-processeur.md` (+ `TEST-panel-GABARIT.md`) | 2a | `socle-v1` |
| TEST-20 | `TEST-20-systeme-interface.md` | 2a | `socle-v1` |
| QA-01 | `QA-01-fonctionnel.md` (+ `QA-GABARIT.md`) | 2a → fin | `qa-ready-N` |
| QA-02 | `QA-02-graphique.md` (+ gabarit) | 2a → fin | `qa-ready-N` |
| QA-03 | `QA-03-robustesse.md` (+ gabarit) | 2a → fin | `qa-ready-N` |
| IMPL-12 | `IMPL-12-disques.md` (+ gabarit) | 2b | `socle-v1`, J1 validé |
| TEST-11 | `TEST-11-disques.md` (+ gabarit) | 2b | idem |
| IMPL-13 | `IMPL-13-partages-reseau.md` (+ gabarit) | 2b | idem |
| TEST-12 | `TEST-12-partages-reseau.md` (+ gabarit) | 2b | idem |
| IMPL-14 | `IMPL-14-personnalisation.md` (+ gabarit) | 2b | idem |
| IMPL-15 | `IMPL-15-utilisateurs-apropos.md` (+ gabarit) | 2b | idem ; API de `crates/customized` (IMPL-14) |
| TEST-13 | `TEST-13-personnalisation-utilisateurs.md` (+ gabarit) | 2b | idem |
| IMPL-20 | `IMPL-20-transition.md` | 3 | panneaux fusionnés |

Les gabarits ne se lancent pas seuls : le prompt de l'agent demande de les lire.

## Cycle d'un bogue

```
QA-0x ou TEST-xx          TEST-xx (périmètre)              IMPL-xx (propriétaire)         auteur
bugs/BUG-<auteur>-nnn ──▶ test(regression): BUG-…      ──▶ fix(<zone>): … (BUG-…)    ──▶ « Vérifié corrigé
(reproduction, preuves)   (échoue, #[ignore] en attente)   (retire le #[ignore])           sur qa-ready-N »
                                   │                                │
                                   └──────────── INTEG-00 fusionne les deux, pose qa-ready-N+1 ─┘
```

Les bogues `BLOQUANT` passent avant toute nouvelle fonctionnalité. Un bogue sans propriétaire clair est attribué par INTEG-00.

## Tester une branche non fusionnée

Un agent de l'équipe Tests qui veut lancer ses tests sur le code d'un implémenteur avant la fusion procède ainsi, sans jamais fusionner la branche de l'implémenteur dans la sienne :

```
T=/tmp/claude-1000/glfos-cc/<ton id>/essai
git worktree add --detach "$T" <ta branche>
git -C "$T" merge --no-commit --no-ff <branche de l'implémenteur>
cd "$T" && nix develop -c cargo test -p <crate>
cd - && git worktree remove --force "$T"
```

Rien n'est commité dans l'essai : c'est un tirage jetable.

## Décisions provisoires (questions ouvertes du §11 de la spec)

Pour ne pas bloquer les agents, ils appliquent ces choix. **À confirmer avec l'équipe** : si un choix change, mets à jour cette section et préviens INTEG-00, qui l'annonce dans `STATE.md`.

| # | Question | Décision provisoire |
|---|---|---|
| 1 | Reconstruction des partages Samba | `boot`, comme nix-samba aujourd'hui |
| 2 | Découpage de glf-customizer | Trois panneaux : Personnalisation, Utilisateurs, À propos |
| 3 | Évolutions de glf-update | Aucune : glf-update 1.5.0 utilisé tel quel |
| 4 | Historique Git | Historique neuf ; les dépôts d'origine sont cités dans les README des panneaux |
| 5 | Fichier de l'ordonnanceur au démarrage | On garde `/var/lib/glf-scx/config.toml` |
| 6 | Liste des partages SMB | `smbclient -L` derrière un port (remplaçable par une crate native plus tard) |
| 7 | JSON comme source de vérité | Oui : `settings.json` avec l'empreinte des `.nix` générés |
| 8 | Attente réseau de glf-update | Rien à changer côté glf-update ; l'interface prévient avant d'appliquer |

## Ce que les agents ne font jamais

Ils ne poussent rien, n'appliquent rien sur le vrai système et ne touchent ni aux anciennes applications ni à `/home/mika/glfos/` (`COMMON.md` §1 et §4). Les vérifications qui ne peuvent se faire que sur le vrai système sont listées dans leurs statuts, pour toi.
