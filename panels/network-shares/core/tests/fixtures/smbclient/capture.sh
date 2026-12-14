#!/usr/bin/env bash
# Faux smbclient de TEST-12 : n'ouvre aucune connexion. Enregistre les arguments
# et la variable PASSWD reçus, puis rejoue une sortie scriptée par capture.env
# (FAKE_OUT, FAKE_ERR, FAKE_CODE, FAKE_LOG, FAKE_SLEEP).
here=$(cd -- "$(dirname -- "$0")" && pwd)
# shellcheck disable=SC1091
. "$here/capture.env"
{
  printf 'ARGS:%s\n' "$*"
  printf 'PASSWD=%s\n' "${PASSWD-<unset>}"
  printf 'STDIN:%s\n' "$(cat)"
} >> "$FAKE_LOG"
[ -n "${FAKE_SLEEP:-}" ] && sleep "$FAKE_SLEEP"
[ -n "${FAKE_OUT:-}" ] && cat -- "$FAKE_OUT"
[ -n "${FAKE_ERR:-}" ] && cat -- "$FAKE_ERR" >&2
exit "${FAKE_CODE:-0}"
