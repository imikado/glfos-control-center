#!/usr/bin/env bash
# Crée le dossier de coordination partagé (hors git) utilisé par tous les agents.
set -euo pipefail

COORD=/home/mika/code/github/glf/glfos-cc-coordination

mkdir -p "$COORD"/{status,bugs,requests,answers,artifacts}
if [ ! -f "$COORD/STATE.md" ]; then
  cat > "$COORD/STATE.md" <<'STATE'
# État global du chantier (écrit par INTEG-00 uniquement)

- **Vague en cours** : 0
- **Étiquettes sur main** : (aucune)
- **Branches fusionnées** : (aucune)
- **Agents actifs** : INTEG-00, IMPL-00, TEST-00
- **Prochaine étape** : fusion de impl-00 → étiquette `contracts-v1` → lancement de la vague 1

## Journal
- <date> : chantier ouvert.
STATE
fi
echo "Dossier de coordination prêt : $COORD"
