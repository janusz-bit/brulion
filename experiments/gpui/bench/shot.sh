#!/usr/bin/env bash
# A screenshot of a program's window in the headless sway (grim): shot.sh OUT.png <command…>
# GRIM: grim's binary. The program gets SHOT_WAIT seconds (default 3) to draw.
set -euo pipefail
out="$1"; shift
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT="$out" "$here/with-sway.sh" bash -c '"$@" & pid=$!; sleep "${SHOT_WAIT:-3}"; "$GRIM" "$OUT"; kill $pid; wait $pid 2>/dev/null || true' \
  shot "$@"
