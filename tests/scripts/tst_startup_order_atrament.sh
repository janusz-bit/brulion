#!/usr/bin/env bash
# tst_startup_order_atrament.sh <scripts/startup-order.py> <brulion-atrament> <cmake/startup-order-atrament.txt> <build>
# The order of the functions of the app's entry without Qt Quick (brulion-atrament, Android's
# libbrulionatrament.so) still names functions this build has: a file left behind by the sources
# orders nothing (scripts/startup-order.py --atrament writes a new one). Only a build like the one it
# was written from ("# build: <type> <processor>" in it; <build>: this one's, the same words) is
# compared: another's inlines and clones differ (a Debug file in a Release build: 14 %, Nix aarch64).
# 77: no python3 or no nm, or a build of another kind.
set -u
script="$1"; app="$2"; order="$3"; build="${4:-}"
written=$(sed -nE 's/^# build: *(.*[^ ]) *$/\1/p' "$order" | head -n1)
if [[ -n $written && $written != "$build" ]]; then
    echo "$(basename "$order") was written from a $written build, this is $build: skipped"
    exit 77
fi
command -v python3 >/dev/null 2>&1 || { echo "no python3: skipped"; exit 77; }
command -v nm >/dev/null 2>&1 || { echo "no nm: skipped"; exit 77; }
[[ -f "$app" ]] || { echo "brulion-atrament is not built ($app): skipped"; exit 77; }
if ! out=$(python3 "$script" --check "$app" --order "$order"); then
    echo "$out"
    echo "FAIL: fewer than half of the names of $(basename "$order") are in this build —"
    echo "      write it again: nix develop -c scripts/startup-order.py --bin <the app> --atrament <brulion-atrament>"
    exit 1
fi
echo "$out"
echo "ok"
