#!/usr/bin/env bash
# Vérifie que le corpus de tests ne contient aucune donnée personnelle.
#
# Échoue (code 1) si un fichier de tests/corpus/ contient :
#   - une empreinte de mot de passe (crypt : $y$, $gy$, $7$, $6$, $5$, $2b$,
#     $1$, $argon2…$, $sha1$, $md5…) ;
#   - une valeur de hashedPassword / initialHashedPassword / password /
#     hashedPasswordFile autre que les valeurs factices autorisées ;
#   - un UUID ou un PARTUUID qui n'a pas la forme factice (premier groupe
#     fait d'un seul chiffre hexadécimal répété, ex. 00000000-…, 22222222-…) ;
#   - un identifiant de volume FAT/NTFS qui n'a pas la forme factice
#     (XXXX-NNNN avec un premier groupe répété, ou 0000000000000NNN) ;
#   - une adresse IPv4 hors des plages de documentation (192.0.2.0/24,
#     198.51.100.0/24, 203.0.113.0/24), du bouclage et de 0.0.0.0 ;
#   - une adresse MAC hors de la plage de documentation 00:00:5e:00:53:xx ;
#   - un nom d'hôte autre que les noms factices autorisés ;
#   - un motif personnel connu (nom d'utilisateur, nom d'hôte réels) ;
#   - un numéro de série de disque qui n'est pas de la forme SERIAL-ANON-n.
#
# Usage : tests/corpus/check-anonymized.sh [dossier]   (défaut : le dossier du script)
#         tests/corpus/check-anonymized.sh --self-test
#
# Motifs personnels supplémentaires : un fichier hors dépôt, une expression
# régulière étendue par ligne, désigné par GLFOS_CC_PERSONAL_PATTERNS.
#
# Mots interdits connus par leur seule empreinte (le mot lui-même ne doit
# apparaître dans aucun fichier du dépôt, ce script compris) : chaque mot
# `[A-Za-z0-9-]+` d'un fichier, mis en minuscules, est comparé à la liste
# FORBIDDEN_SHA256 (`<longueur>:<sha256>`), complétée par la variable
# facultative GLFOS_CC_FORBIDDEN_SHA256 (même format, séparés par des espaces).
# Ajouter un nom : printf '%s' "<nom en minuscules>" | sha256sum
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Motifs personnels connus (système d'origine du corpus).
KNOWN_PERSONAL=()

# Mots interdits par empreinte : nom d'hôte et nom d'utilisateur réels du système d'origine.
FORBIDDEN_SHA256=(
    '14:adcae2299e2a5f8c308533d3f1dba0fb4eb1ac95c887bccd38ce2f4dcc6e7cf4'
    '4:1567e79a15758616ee6c7bccbbd6f2bafcf3de6c49e7dd31fe6cd8a63d944359'
)

# Mots d'un fichier dont l'empreinte est interdite (seuls les mots d'une
# longueur présente dans la liste sont hachés).
forbidden_words() {
    local f="$1" entry len sum word
    local -a entries=("${FORBIDDEN_SHA256[@]}")
    # Découpage volontaire de la variable sur les espaces.
    # shellcheck disable=SC2206
    [ -n "${GLFOS_CC_FORBIDDEN_SHA256:-}" ] && entries+=(${GLFOS_CC_FORBIDDEN_SHA256})
    for entry in "${entries[@]}"; do
        len="${entry%%:*}"
        sum="${entry#*:}"
        while IFS= read -r word; do
            if [ "$(printf '%s' "$word" | sha256sum | cut -d' ' -f1)" = "$sum" ]; then
                printf '%s\n' "$word"
            fi
        done < <(grep -oE '[A-Za-z0-9-]+' "$f" | tr 'A-Z' 'a-z' | awk -v n="$len" 'length($0) == n' | sort -u)
    done
}

# Valeurs factices autorisées.
FAKE_HASH='$ANONYMIZED$NOT-A-REAL-HASH'
ALLOWED_HOSTNAMES='glf-host|glf-desktop|glf-laptop|nixos|nas|nas\.example|server\.example|fileserver\.example'

fail=0
report() {
    # $1 = fichier, $2 = règle, $3 = lignes fautives
    echo "ÉCHEC [$2] $1" >&2
    printf '%s\n' "$3" | head -n 5 | sed 's/^/    /' >&2
    fail=1
}

check_file() {
    local f="$1" hits

    # Empreintes crypt(3) et assimilées.
    hits="$(grep -nE '\$(y|gy|7|6|5|2a|2b|2y|1|md5|sha1|argon2(id|i|d)?|pbkdf2[-a-z0-9]*)\$' "$f" || true)"
    [ -n "$hits" ] && report "$f" "empreinte de mot de passe" "$hits"

    # Valeurs de mots de passe : seule la valeur factice est permise.
    hits="$(grep -nE '(hashedPassword|initialHashedPassword|initialPassword|[^A-Za-z]password)[[:space:]]*=[[:space:]]*"' "$f" \
        | grep -vF "\"$FAKE_HASH\"" || true)"
    [ -n "$hits" ] && report "$f" "mot de passe non factice" "$hits"

    # UUID : premier groupe = un seul chiffre hexadécimal répété.
    hits="$(grep -noiE '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}' "$f" \
        | grep -viE ':([0-9a-f])\1{7}-' || true)"
    [ -n "$hits" ] && report "$f" "UUID non factice" "$hits"

    # Identifiants de volume FAT (XXXX-XXXX) dans un chemin by-uuid.
    hits="$(grep -noiE 'by-uuid/[0-9a-f]{4}-[0-9a-f]{4}([^0-9a-f-]|$)' "$f" \
        | grep -viE 'by-uuid/([0-9a-f])\1{3}-' || true)"
    [ -n "$hits" ] && report "$f" "identifiant FAT non factice" "$hits"

    # Identifiants NTFS (16 hexadécimaux) dans un chemin by-uuid.
    hits="$(grep -noiE 'by-uuid/[0-9a-f]{16}([^0-9a-f-]|$)' "$f" \
        | grep -viE 'by-uuid/0{12}' || true)"
    [ -n "$hits" ] && report "$f" "identifiant NTFS non factice" "$hits"

    # IPv4 hors documentation.
    hits="$(grep -noE '(^|[^0-9.])([0-9]{1,3}\.){3}[0-9]{1,3}([^0-9.]|$)' "$f" \
        | grep -vE '(192\.0\.2\.|198\.51\.100\.|203\.0\.113\.|127\.0\.0\.1|0\.0\.0\.0)' || true)"
    [ -n "$hits" ] && report "$f" "adresse IPv4" "$hits"

    # MAC hors documentation.
    hits="$(grep -noiE '([0-9a-f]{2}:){5}[0-9a-f]{2}' "$f" | grep -viE '00:00:5e:00:53:' || true)"
    [ -n "$hits" ] && report "$f" "adresse MAC" "$hits"

    # Noms d'hôte.
    # Chaque occurrence est examinée (-o), y compris dans une chaîne JSON
    # échappée (\"…\") ; une valeur calculée (sans guillemet) est signalée.
    hits="$(grep -noE 'hostName[[:space:]]*=[[:space:]]*(lib\.mkForce[[:space:]]*)?\\?"?[^"\\;]*' "$f" \
        | grep -vE "hostName[[:space:]]*=[[:space:]]*(lib\.mkForce[[:space:]]*)?\\\\?\"($ALLOWED_HOSTNAMES)\$" || true)"
    [ -n "$hits" ] && report "$f" "nom d'hôte non factice" "$hits"

    # Numéros de série (lsblk).
    hits="$(grep -nE '"serial"[[:space:]]*:[[:space:]]*"' "$f" | grep -vE '"SERIAL-ANON-[0-9]+"' || true)"
    [ -n "$hits" ] && report "$f" "numéro de série" "$hits"

    # Mots interdits connus par empreinte : seules les lignes sont signalées,
    # jamais le mot.
    local w lines
    while IFS= read -r w; do
        [ -z "$w" ] && continue
        lines="$(grep -niF -- "$w" "$f" | cut -d: -f1 | tr '\n' ' ')"
        report "$f" "mot interdit (empreinte)" "lignes : $lines"
    done < <(forbidden_words "$f")

    # Motifs personnels connus.
    local p
    for p in "${KNOWN_PERSONAL[@]}"; do
        hits="$(grep -niE -- "$p" "$f" || true)"
        [ -n "$hits" ] && report "$f" "motif personnel" "$hits"
    done
    if [ -n "${GLFOS_CC_PERSONAL_PATTERNS:-}" ] && [ -f "$GLFOS_CC_PERSONAL_PATTERNS" ]; then
        while IFS= read -r p; do
            [ -z "$p" ] && continue
            hits="$(grep -niE -- "$p" "$f" || true)"
            [ -n "$hits" ] && report "$f" "motif personnel (fichier)" "$hits"
        done < "$GLFOS_CC_PERSONAL_PATTERNS"
    fi
    return 0
}

check_dir() {
    local dir="$1" f count=0
    while IFS= read -r -d '' f; do
        # Le script lui-même contient les motifs qu'il cherche.
        [ "$f" -ef "$HERE/check-anonymized.sh" ] && continue
        check_file "$f"
        count=$((count + 1))
    done < <(find "$dir" -type f -print0 | sort -z)
    if [ "$fail" -ne 0 ]; then
        echo "Corpus NON anonymisé : corriger les fichiers ci-dessus avant de commiter." >&2
        return 1
    fi
    echo "Corpus anonymisé : $count fichiers vérifiés."
}

self_test() {
    # Chaque cas fautif doit faire échouer le script ; le cas propre doit passer.
    local tmp ok=0
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/check-anon.XXXXXX")"
    trap 'rm -rf "$tmp"' RETURN
    local -a bad=(
        'hashedPassword = "$y$j9T$abcdefghijkl$mnopqrstuvwxyz0123456789ABCDEFGHIJ";'
        'users.users.root.hashedPassword = "$6$salt$hash";'
        'initialHashedPassword = "autre";'
        'device = "/dev/disk/by-uuid/3f2a9c1e-1234-4abc-8def-0123456789ab";'
        'device = "/dev/disk/by-uuid/1A2B-3C4D";'
        'device = "//10.1.2.3/share";'
        'networking.hostName = "my-real-pc";'
        'ether 3c:22:fb:12:34:56'
        '"serial": "S4EVNX0N123456",'
        '"x": "networking.hostName = lib.mkForce \\"real-pc\\";"'
    )
    # Mot interdit par empreinte, fourni par la variable facultative.
    bad+=('description = "machine Secret-Host-Xyz";')
    # Nom d'utilisateur réel du système d'origine (empreinte intégrée), reconstitué sans le littéral.
    bad+=("users.users.$(printf '%s%s' mi ka) = {")
    local secret_sum
    secret_sum="$(printf '%s' 'secret-host-xyz' | sha256sum | cut -d' ' -f1)"
    export GLFOS_CC_FORBIDDEN_SHA256="15:$secret_sum ${GLFOS_CC_FORBIDDEN_SHA256:-}"
    local i=0 line
    for line in "${bad[@]}"; do
        mkdir -p "$tmp/bad$i"
        printf '%s\n' "$line" > "$tmp/bad$i/f.nix"
        if (fail=0; check_dir "$tmp/bad$i" >/dev/null 2>&1); then
            echo "self-test : NON détecté : $line" >&2
            ok=1
        fi
        i=$((i + 1))
    done
    mkdir -p "$tmp/good"
    cat > "$tmp/good/f.nix" <<'EOF'
networking.hostName = "glf-host";
users.users.glfuser.hashedPassword = "$ANONYMIZED$NOT-A-REAL-HASH";
fileSystems."/" = { device = "/dev/disk/by-uuid/00000000-0000-4000-8000-0000000000a1"; };
fileSystems."/boot" = { device = "/dev/disk/by-uuid/AAAA-0001"; };
fileSystems."/w" = { device = "/dev/disk/by-uuid/0000000000000F03"; };
fileSystems."/media/nas" = { device = "//192.0.2.10/partage"; };
version = "34.0.0"; mac = "00:00:5e:00:53:01"; "serial": "SERIAL-ANON-1",
"x": "networking.hostName = lib.mkForce \"glf-laptop\";"
EOF
    if ! (fail=0; check_dir "$tmp/good" >/dev/null 2>&1); then
        echo "self-test : faux positif sur le fichier propre" >&2
        (fail=0; check_dir "$tmp/good") || true
        ok=1
    fi
    if [ "$ok" -eq 0 ]; then echo "self-test : OK (${#bad[@]} cas fautifs détectés, aucun faux positif)"; fi
    return "$ok"
}

if [ "${1:-}" = "--self-test" ]; then
    self_test
else
    check_dir "${1:-$HERE}"
fi
