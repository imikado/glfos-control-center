#!/usr/bin/env bash
# Captures d'écran du Control Center avec des données factices (spec §8.2) :
# l'application est lancée en mode `--demo` (aucun accès au système, IMPL-04)
# dans un affichage virtuel (xvfb), une fois par panneau inscrit, par langue
# et par thème. Successeur de tools/take_screenshots.py de glfos-nix-samba.
#
#   nix develop -c tools/screenshots/take-screenshots.sh --out /tmp/claude-1000/shots
#
# Options :
#   --out <dossier>      dossier des captures (obligatoire)
#   --app <binaire>      glfos-control-center à lancer (défaut : `nix build`
#                        du dépôt, pour avoir traductions et icônes installées)
#   --langs "fr en"      langues (défaut : fr en)
#   --themes "light dark" thèmes (défaut : light dark)
#   --panels "a b"       panneaux (défaut : tous ceux du registre)
#   --size 1280x800      taille de l'écran virtuel
#   --delay 2            secondes d'attente après l'apparition de la fenêtre
#   --list               affiche ce qui serait capturé, sans rien lancer
#
# Fichiers produits : <panneau>-<langue>-<thème>.png, plus home-<langue>-<thème>.png
# (fenêtre sans --panel), et index.txt.
#
# Rendu : GSK_RENDERER=cairo et GDK_BACKEND=x11 sont forcés (le rendu GL par
# défaut donne une image noire sous Xvfb sans DRI3).
#
# Outils : xvfb-run et xdotool (devShell), `import` d'ImageMagick (pris dans
# nixpkgs, verrouillé par le flake du dépôt, s'il manque).
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
out="" app="" langs="fr en" themes="light dark" panels="" size="1280x800" delay=2 list=0
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out=$2; shift 2 ;;
    --app) app=$2; shift 2 ;;
    --langs) langs=$2; shift 2 ;;
    --themes) themes=$2; shift 2 ;;
    --panels) panels=$2; shift 2 ;;
    --size) size=$2; shift 2 ;;
    --delay) delay=$2; shift 2 ;;
    --list) list=1; shift ;;
    -h|--help) sed -n "2,28p" "$0"; exit 0 ;;
    *) echo "unknown option: $1 (see --help)" >&2; exit 64 ;;
  esac
done

if [ -z "$panels" ]; then
  # Identifiants du registre compilé (même source que la barre latérale).
  json=$(cd "$root" && cargo run --quiet --package xtask --features registry --bin xtask-registry -- descriptors)
  panels=$(printf '%s' "$json" | grep -o '"id":"[^"]*"' | cut -d'"' -f4 | tr '\n' ' ')
fi

locale_of() {
  case "$1" in
    *_*) echo "$1.UTF-8" ;;
    en) echo "en_US.UTF-8" ;;
    br) echo "br_FR.UTF-8" ;;
    wa) echo "wa_BE.UTF-8" ;;
    pt) echo "pt_PT.UTF-8" ;;
    *) echo "${1}_$(echo "$1" | tr '[:lower:]' '[:upper:]').UTF-8" ;;
  esac
}

shots=()
for lang in $langs; do
  for theme in $themes; do
    shots+=("home $lang $theme")
    for panel in $panels; do
      shots+=("$panel $lang $theme")
    done
  done
done

if [ "$list" = 1 ]; then
  for s in "${shots[@]}"; do
    set -- $s
    echo "$1-$2-$3.png  (--panel ${1/home/<none>}, LANG=$(locale_of "$2"), $3)"
  done
  exit 0
fi

[ -n "$out" ] || { echo "--out <dir> is required" >&2; exit 64; }
mkdir -p "$out"
out=$(cd "$out" && pwd)

if [ -z "$app" ]; then
  link="$out/.result"
  nix build "$root" --out-link "$link"
  app="$link/bin/glfos-control-center"
fi
[ -x "$app" ] || { echo "not executable: $app" >&2; exit 1; }

if ! command -v import >/dev/null; then
  exec nix shell --inputs-from "$root" nixpkgs#imagemagick -c "$0" --out "$out" --app "$app" \
    --langs "$langs" --themes "$themes" --panels "$panels" --size "$size" --delay "$delay"
fi
for tool in xvfb-run xdotool; do
  command -v "$tool" >/dev/null || { echo "$tool is missing: run inside nix develop" >&2; exit 1; }
done

# Une capture : lance l'application dans un écran virtuel, attend sa
# fenêtre, la capture, l'arrête. Ne touche jamais au système (--demo).
capture() {
  local panel=$1 lang=$2 theme=$3 file=$4
  local args=(--demo)
  [ "$panel" = home ] || args+=(--panel "$panel")
  LANGUAGE=$lang LANG=$(locale_of "$lang") LC_ALL=$(locale_of "$lang") \
  ADW_DEBUG_COLOR_SCHEME=prefer-$theme GTK_A11Y=none NO_AT_BRIDGE=1 \
  GSK_RENDERER=cairo GDK_BACKEND=x11 \
  APP="$app" FILE="$file" DELAY="$delay" SIZE="$size" APPARGS="${args[*]}" \
    xvfb-run --auto-servernum --server-args="-screen 0 ${size}x24" bash -c '
      "$APP" $APPARGS &
      pid=$!
      # GTK4 sous Xvfb sans WM_CLASS : recherche par nom (vide).
      wid=$(timeout 30 xdotool search --sync --onlyvisible --name "" | head -n 1) || true
      if [ -z "$wid" ]; then
        kill "$pid" 2>/dev/null || true
        echo "no window: does glfos-control-center support --demo and --panel yet (IMPL-04)?" >&2
        exit 1
      fi
      sleep "$DELAY"
      # `import -window <id>` rend noir sans DRI3 : capture de la racine, rognée.
      # Fenêtre de application : ni la racine ni les fenêtres minuscules.
      for w in $(xdotool search --onlyvisible --name ""); do
        eval "$(xdotool getwindowgeometry --shell "$w")"
        [ "$WIDTH" -gt 100 ] && [ "$WIDTH" -lt "${SIZE%x*}" ] && break
      done
      import -window root -crop "${WIDTH}x${HEIGHT}+${X}+${Y}" +repage "$FILE"
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    '
}

index="$out/index.txt"
: > "$index"
failed=0
for s in "${shots[@]}"; do
  set -- $s
  file="$out/$1-$2-$3.png"
  if capture "$1" "$2" "$3" "$file"; then
    echo "$1-$2-$3.png" >> "$index"
    echo "ok      $file"
  else
    echo "FAILED  $file" >&2
    failed=1
  fi
done
exit "$failed"
