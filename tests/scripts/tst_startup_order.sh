#!/usr/bin/env bash
# tst_startup_order.sh <scripts/startup-order.py> <the built app>
# The order of the app's functions in the program (cmake/startup-order.txt) still names functions
# this build has: a file left behind by the sources orders nothing (scripts/startup-order.py
# writes a new one). 77: no python3 or no nm here.
set -u
script="$1"; app="$2"
command -v python3 >/dev/null 2>&1 || { echo "no python3: skipped"; exit 77; }
command -v nm >/dev/null 2>&1 || { echo "no nm: skipped"; exit 77; }
[[ -f "$app" ]] || { echo "the app is not built ($app): skipped"; exit 77; }
if ! python3 "$script" --check "$app"; then
    echo "FAIL: fewer than half of the names of cmake/startup-order.txt are in this build —"
    echo "      write it again: nix develop -c scripts/startup-order.py --bin <an optimised build of the app>"
    exit 1
fi

# A file many of whose names the build lacks is stale: under --warn-below it says so (in GitHub
# Actions as a warning of the run, which its summary page shows), and still passes above half.
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
# (One with a size, as the script counts them: `nm -S`'s four fields — a sanitizer build's first
# function symbols have none.)
real=$(nm -S --defined-only "$app" | awk 'NF == 4 && $3 ~ /^[tT]$/ {print $4; exit}')
[[ -n $real ]] || { echo "FAIL: no function in $app"; exit 1; }
printf '# test\n%s\n%s\nno_such_function_1\n' "$real" "$real" >"$tmp/order.txt"
out=$(GITHUB_ACTIONS=true python3 "$script" --check "$app" --order "$tmp/order.txt" --warn-below 90) ||
    { echo "FAIL: 2 of 3 names found should pass: $out"; exit 1; }
grep -q '^::warning file=cmake/startup-order.txt::' <<<"$out" || { echo "FAIL: no warning: $out"; exit 1; }
out=$(python3 "$script" --check "$app" --order "$tmp/order.txt" --warn-below 60)
! grep -q '::warning' <<<"$out" || { echo "FAIL: a warning above the limit: $out"; exit 1; }
printf '%s\nno_such_function_1\nno_such_function_2\n' "$real" >"$tmp/order.txt"
! python3 "$script" --check "$app" --order "$tmp/order.txt" >/dev/null || { echo "FAIL: 1 of 3 passed"; exit 1; }
echo "ok"
