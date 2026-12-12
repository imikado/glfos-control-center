#!/usr/bin/env bash
# Crée le worktree et la branche d'un agent, à partir de main.
# Usage : new-worktree.sh <ID>   (ex. IMPL-10, TEST-00, QA-01)
set -euo pipefail

[ $# -eq 1 ] || { echo "usage: $0 <ID>" >&2; exit 2; }
REPO=/home/mika/code/github/glf/glfos-control-center
ID=$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')
case "$ID" in
  impl-[0-9][0-9]|test-[0-9][0-9]|qa-[0-9][0-9]|integ-00) ;;
  *) echo "ID invalide : $1" >&2; exit 2 ;;
esac
DEST=/home/mika/code/github/glf/worktrees/$ID

if [ -d "$DEST" ]; then
  echo "Le worktree existe déjà : $DEST"
  exit 0
fi
mkdir -p "$(dirname "$DEST")"
if git -C "$REPO" show-ref --verify --quiet "refs/heads/$ID"; then
  git -C "$REPO" worktree add "$DEST" "$ID"
else
  git -C "$REPO" worktree add -b "$ID" "$DEST" main
fi
mkdir -p "/tmp/claude-1000/glfos-cc/$ID"
echo "Worktree prêt : $DEST (branche $ID)"
echo "Lance l'agent depuis ce dossier : cd $DEST && claude"
