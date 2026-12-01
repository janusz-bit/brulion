#!/usr/bin/env bash
# tst_startup_order_atrament.sh <scripts/startup-order.py> <brulion-atrament> <cmake/startup-order-atrament.txt>
# The order of the functions of the app's entry without Qt Quick (brulion-atrament, Android's
# libbrulionatrament.so) still names functions this build has: a file left behind by the sources
# orders nothing (scripts/startup-order.py --atrament writes a new one). 77: no python3 or no nm.
set -u
script="$1"; app="$2"; order="$3"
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
