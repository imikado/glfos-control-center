#!/usr/bin/env bash
# Met à jour les traductions po/*.po d'après le modèle du domaine
# glfos-control-center (§8.4), après `cargo xtask i18n`.
#
#   nix develop -c cargo xtask i18n      # po/POTFILES et po/glfos-control-center.pot
#   nix develop -c po/update-po.sh       # fusion dans chaque po/<langue>.po
#
# Les .po appartiennent aux traducteurs (IMPL-20) : ce script ne fait que
# msgmerge, sans rien retirer à la main.
set -euo pipefail
cd "$(dirname "$0")/.."

pot=po/glfos-control-center.pot
[ -f "$pot" ] || { echo "missing $pot: run cargo xtask i18n first" >&2; exit 1; }

found=0
for po in po/*.po; do
  [ -e "$po" ] || continue
  found=1
  msgmerge --quiet --update --backup=none --previous "$po" "$pot"
  printf '%s: ' "$po"
  msgfmt --check --statistics -o /dev/null "$po"
done
[ "$found" = 1 ] || echo "no po/*.po yet: nothing to merge"
