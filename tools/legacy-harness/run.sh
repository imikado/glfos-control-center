#!/usr/bin/env bash
# Harnais de caractérisation des anciennes applications GLF OS.
#
# Copie le code de l'ancienne application dans un dossier temporaire, l'y
# compile ou l'y exécute sur le corpus (tests/corpus/), puis enregistre les
# résultats en JSON dans tests/corpus/expected/legacy/<application>/.
#
# Le code d'origine n'est jamais modifié ni compilé dans son dossier, et il
# n'est jamais commité dans ce dépôt : seuls les résultats le sont.
#
# Usage : tools/legacy-harness/run.sh [application…]
#   applications : nix-firewall-mngt nix-disk glf-scx glfos-nix-samba glf-customizer
#   (toutes si aucune n'est donnée)
#
# Variables :
#   GLF_LEGACY_APPS  dossier des anciennes applications
#                    (défaut : /home/mika/code/github/glf/apps)
#   GLF_HARNESS_TMP  dossier de travail
#                    (défaut : /tmp/claude-1000/glfos-cc/test-00/legacy)
#
# Outils : cargo/rustc, python3, nix et nixfmt sont pris dans `nix shell`
# (nixpkgs du registre) ; CARGO_HOME est placé dans le dossier de travail
# pour ne rien écrire dans le $HOME de l'utilisateur.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
CORPUS="$REPO/tests/corpus"
APPS="${GLF_LEGACY_APPS:-/home/mika/code/github/glf/apps}"
TMP="${GLF_HARNESS_TMP:-/tmp/claude-1000/glfos-cc/test-00/legacy}"

export CARGO_HOME="$TMP/cargo-home"
export CARGO_TARGET_DIR="$TMP/target"
# Fichiers temporaires des harnais (jamais /tmp à la racine).
export TMPDIR="$TMP/tmp"
mkdir -p "$TMP" "$CARGO_HOME" "$TMPDIR"

ALL_APPS=(nix-firewall-mngt nix-disk glf-scx glfos-nix-samba glf-customizer)
if [ "$#" -eq 0 ]; then set -- "${ALL_APPS[@]}"; fi

in_nix() {
    # Outils de build hors du système : rien n'est installé globalement.
    nix shell nixpkgs#cargo nixpkgs#rustc nixpkgs#gcc nixpkgs#python3 nixpkgs#nixfmt \
        nixpkgs#pkg-config -c "$@"
}

# PKG_CONFIG_PATH pour glib-2.0 (glf-customizer) : dossiers pkgconfig de la
# clôture de glib.dev, sans rien installer.
glib_pkg_config_path() {
    local dev p d out=""
    dev="$(nix build --no-link --print-out-paths nixpkgs#glib.dev)"
    for p in $(nix path-info -r "$dev"); do
        for d in "$p/lib/pkgconfig" "$p/share/pkgconfig"; do
            [ -d "$d" ] && out="$out$d:"
        done
    done
    printf '%s' "$out"
}

# Métadonnées de l'ancienne application : version, commit, arbre modifié ou non.
write_meta() {
    local app="$1" out="$2" version="$3"
    local commit dirty
    commit="$(git -C "$APPS/$app" rev-parse HEAD 2>/dev/null || echo inconnu)"
    if [ -n "$(git -C "$APPS/$app" status --porcelain 2>/dev/null)" ]; then dirty=true; else dirty=false; fi
    mkdir -p "$out"
    cat > "$out/_meta.json" <<EOF
{
  "application": "$app",
  "version": "$version",
  "commit": "$commit",
  "working_tree_modified": $dirty,
  "harness": "tools/legacy-harness/$app"
}
EOF
}

cargo_version() {
    sed -n 's/^version *= *"\(.*\)"/\1/p' "$1/Cargo.toml" | head -n1
}

# Crate Rust jetable : main.rs du harnais + modules recopiés de l'application.
run_rust() {
    local app="$1"; shift
    local modules=("$@")
    local work="$TMP/$app"
    local out="$CORPUS/expected/legacy/$app"
    rm -rf "$work"
    mkdir -p "$work/src"
    cp "$HERE/$app/Cargo.toml" "$work/Cargo.toml"
    cp "$HERE/$app/main.rs" "$work/src/main.rs"
    for m in "${modules[@]}"; do
        cp -r "$APPS/$app/src/$m" "$work/src/$m"
    done
    # Versions de dépendances figées : Cargo.lock du harnais s'il existe,
    # sinon celui de l'application d'origine comme point de départ.
    if [ -f "$HERE/$app/Cargo.lock" ]; then
        cp "$HERE/$app/Cargo.lock" "$work/Cargo.lock"
    elif [ -f "$APPS/$app/Cargo.lock" ]; then
        cp "$APPS/$app/Cargo.lock" "$work/Cargo.lock"
    fi
    chmod -R u+w "$work"
    rm -rf "$out"
    (cd "$work" && in_nix cargo run --quiet --release --manifest-path "$work/Cargo.toml" -- "$CORPUS" "$out" 2>"$work/stderr.log")
    cp "$work/Cargo.lock" "$HERE/$app/Cargo.lock"
    write_meta "$app" "$out" "$(cargo_version "$APPS/$app")"
    echo "[$app] résultats : ${out#"$REPO"/}"
}

run_python() {
    local app="$1"
    local work="$TMP/$app"
    local out="$CORPUS/expected/legacy/$app"
    rm -rf "$work"
    mkdir -p "$work"
    cp -r "$APPS/$app/src" "$work/src"
    chmod -R u+w "$work"
    rm -rf "$out"
    (cd "$work" && in_nix python3 -I "$HERE/$app/harness.py" "$work/src" "$CORPUS" "$out")
    write_meta "$app" "$out" "$(cat "$APPS/$app/src/VERSION" 2>/dev/null || echo inconnue)"
    echo "[$app] résultats : ${out#"$REPO"/}"
}

for app in "$@"; do
    case "$app" in
        nix-firewall-mngt) run_rust "$app" models utils ;;
        nix-disk) run_rust "$app" models utils ;;
        glf-scx) run_rust "$app" lib.rs ;;
        glf-customizer)
            PKG_CONFIG_PATH="$(glib_pkg_config_path)" run_rust "$app" domain infrastructure application ;;
        glfos-nix-samba) run_python "$app" ;;
        *) echo "application inconnue : $app" >&2; exit 2 ;;
    esac
done
