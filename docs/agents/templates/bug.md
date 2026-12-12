# BUG-<ID auteur>-<nnn> — <titre court>

- **Auteur** : <ID>
- **Propriétaire présumé** : <ID du propriétaire du code, voir COMMON.md §5>
- **Gravité** : BLOQUANT (perte de données, sécurité, plantage, application impossible) | MAJEUR (fonction cassée, régression par rapport à l'ancienne application) | MINEUR (contournable) | COSMÉTIQUE (graphique, texte)
- **Type** : fonctionnel | graphique | accessibilité | robustesse | sécurité | traduction
- **Commit testé** : `<hash>` (branche `main` ou `<branche>`)
- **Référence spec** : §x.y
- **Ancienne application** (si régression) : <nom>, comportement d'origine : …

## Étapes pour reproduire
1. Environnement : `GLFOS_CC_ROOT=…`, données de départ : `artifacts/<ID>/…`
2. …

## Résultat attendu
…

## Résultat obtenu
…

## Preuves
- Capture : `artifacts/<ID>/BUG-…-1.png`
- Journal : `artifacts/<ID>/BUG-…-log.txt`

## Suivi (rempli par l'auteur uniquement)
- Test de régression : `<commit test(regression)>` par <TEST-xx>
- Correction : `<commit fix>` par <IMPL-xx>
- Vérifié corrigé sur `<commit>` le <date> | Rouvert : <raison>
