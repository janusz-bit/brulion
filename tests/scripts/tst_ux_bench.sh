#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Tests the UX benchmark's harness (scripts/ux-bench/, docs/UX-BENCHMARK.md) without starting an
# app: it drives the Tauri v2 desktop app through scripts/app-control.sh and names nothing of the
# removed C++/Qt app (build-clang, scripts/dev-build.sh, Qt's environment, brulion-bridge); every
# script parses; and lib/sample-notebook.mjs writes the English sample notebook from the Rust
# core's texts at a given clock — every file of demo_vault_files(), the dates filled in, today's
# journal with the items the scenarios aim at. The smoke run of the real app is
# `scripts/ux-bench/run-round.sh --round 0 --out <dir> --apps brulion` (docs/UX-BENCHMARK.md).
#
# Needs bash, node and git (nix develop has them). Usage: tests/scripts/tst_ux_bench.sh
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
bench=$root/scripts/ux-bench
failed=0
pass() { echo "PASS   : $*"; }
fail() { echo "FAIL!  : $*"; failed=1; }
check() {
  local what=$1
  shift
  if "$@"; then pass "$what"; else fail "$what"; fi
}

# What the harness names.
stale=$(grep -rnE 'build-clang|dev-build\.sh|brulion-bridge|QT_[A-Z_]+|\bQt\b|\.qml\b|--new-look|--demo\b' \
  "$bench" --include='*.sh' --include='*.mjs' || true)
check "scripts/ux-bench names nothing of the removed Qt app" test -z "$stale"
[[ -z $stale ]] || echo "$stale"
check "lib/brulion-app.mjs starts the app through scripts/app-control.sh" \
  grep -q "app-control.sh" "$bench/lib/brulion-app.mjs"
check "run-round.sh builds the Tauri app with the custom protocol" \
  grep -q -- "--bin brulion --features tauri/custom-protocol" "$bench/run-round.sh"
check "run-round.sh builds brulion-cli" grep -q -- "-p brulion-cli" "$bench/run-round.sh"
check "run-round.sh stops its app-control instances on exit" grep -q "trap cleanup EXIT" "$bench/run-round.sh"

# Every script parses.
for f in "$bench"/*.sh; do
  check "bash -n $(basename "$f")" bash -n "$f"
done
for f in "$bench"/*.mjs "$bench"/lib/*.mjs; do
  check "node --check ${f#"$bench"/}" node --check "$f"
done

# The sample notebook at a fixed clock.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
nb=$tmp/Sample
check "sample-notebook.mjs writes the notebook" node "$bench/lib/sample-notebook.mjs" "$nb" "2026-12-04 10:00"
count=$(find "$nb" -type f | wc -l)
check "16 files (the 15 of demo_vault_files() and .brulion/config.json): $count" test "$count" -eq 16
for f in "Welcome to Brulion.md" "Projects/Home renovation.md" "Recipes.md" "Learning/Spanish.md" \
  "templates/journal.md" "journals/2026-12-04.md" "journals/2026-12-03.md" "journals/2026-11-27.md" \
  "journals/2026-12-01.md" "journals/2026-11-20.md" "Projects/Home renovation plan.canvas" \
  "assets/floor-plan.svg" "Workout plan A.md" "Books 2026.md" "templates/Meeting.md"; do
  check "has $f" test -s "$nb/$f"
done
check "today's journal has \"Dinner idea\" and its sub-item" \
  grep -q "^  - or tomato soup" "$nb/journals/2026-12-04.md"
check "today's journal ends with \"Quick notes…\"" grep -q "^- Quick notes (Ctrl+Shift+N" "$nb/journals/2026-12-04.md"
check "the task's date is filled in (in two days)" grep -q "order the paint 📅 2026-12-06" "$nb/journals/2026-12-04.md"
left=$(grep -rnoE '\{(today|yesterday|weekAgo|tomorrow|in2|in3|in5|nextMonday|nextSaturday|next10th|docs)\}' "$nb" || true)
check "no placeholder is left" test -z "$left"
[[ -z $left ]] || echo "$left"
check "new pages are outlines (.brulion/config.json)" grep -q '"pageMode": "outline"' "$nb/.brulion/config.json"
check "a second run into the same folder is refused" bash -c "! node '$bench/lib/sample-notebook.mjs' '$nb' '2026-12-04 10:00' 2>/dev/null"

echo
if [[ $failed == 0 ]]; then echo "Totals: all passed"; else echo "Totals: FAILED"; exit 1; fi
