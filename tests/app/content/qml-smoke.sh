#!/usr/bin/env bash
# QML smoke test of the content views (ctest tst_content_qml): opens JournalsView, PageView (a
# page, a daily note, a missing page, the rename / export dialogs, the side panel, pages named by
# tags: a tag's page not written yet with its references, one with a sub-tag), AllPagesView,
# TagsView (all tags, a tag's overview), SearchView, TrashView, CleanupView and HistoryView in the real app with the
# sample notebook, desktop and phone sizes, headless, and fails when the app does not start or QML
# reports a warning or error from one of these files (binding loops, type errors, missing
# properties, layout loops). Every run is bounded (BRULION_SMOKE_RUN_TIMEOUT seconds, default 60):
# a view that never settles — a layout or polish loop Qt reports nothing about — fails its route
# at once instead of the whole test timing out.
#
#   tests/app/content/qml-smoke.sh <brulion binary> <scratch dir>
set -uo pipefail
bin="$1"
work="$2"
run_timeout="${BRULION_SMOKE_RUN_TIMEOUT:-60}"
rm -rf "$work"
mkdir -p "$work"

routes=(
  journals
  '{"view":"journals","open":"jump"}'
  '{"view":"journals","open":"write"}'
  '{"view":"journals","date":"2026-10-13"}'
  '{"view":"journal","date":"2026-10-13"}'
  '{"view":"page","path":"Projekty/Remont mieszkania.md"}'
  '{"view":"page","path":"Projekty/Remont mieszkania.md","open":"rename"}'
  '{"view":"page","path":"Projekty/Remont mieszkania.md","open":"export"}'
  '{"view":"page","path":"Książki 2026.md","open":"unlinked"}'
  '{"view":"page","path":"Nowa strona.md"}'
  '{"view":"page","path":"Witaj w Brulionie.md","open":"outline"}'
  '{"view":"journal","date":"2026-10-13","open":"calendar"}'
  '{"view":"page","path":"Projekty/Remont mieszkania.md","open":"links"}'
  allPages
  '{"view":"allPages","sort":"modified"}'
  tags
  '{"view":"tag","tag":"praca"}'
  '{"view":"tag","tag":"pomysł","overview":true}'
  '{"view":"page","path":"pomysł.md"}'
  '{"view":"page","path":"projekt.md"}'
  '{"view":"search","query":"remont"}'
  search
  trash
  cleanup
  '{"view":"cleanup","kind":"attachments","selected":["brak.md"]}'
  '{"view":"history","path":"Witaj w Brulionie.md"}'
  '{"view":"settings","section":"backups"}'
  replace
  '{"view":"replace","query":"remont","replacement":"naprawa"}'
  '{"view":"page","path":"Projekty/Remont mieszkania.md","open":"find"}'
)
pattern='qml/(content/|views/(JournalsView|PageView|AllPagesView|TagsView|SearchView|TrashView|CleanupView|ReplaceView|HistoryView)|shell/ShellBackupSettings|editor/FindBar)'

# One run: the route at one size, in its own folder ($run, tests/app/smoke-runs.sh).
run_route() {
  local size="$1" route="$2" geometry
  if [[ "$size" == desktop ]]; then geometry=(--size 1280x800); else geometry=(--size 412x915 --touch); fi
  local home="$run/home" log="$run/log.txt" status
  XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data" XDG_CACHE_HOME="$home/cache" XDG_STATE_HOME="$home/state" \
    timeout --kill-after=10 "$run_timeout" "$bin" --demo --route "$route" --no-single-instance "${geometry[@]}" --now "2026-10-14 10:00" \
    --locale pl --delay 1500 --screenshot "$run/shot.png" 2> "$log"
  status=$?
  if (( status == 124 || status == 137 )); then
    echo "FAIL: the app hung for $route ($size): no screenshot within ${run_timeout} s (a layout or polish loop?)"
    tail -n 20 "$log"
    return 1
  fi
  if (( status != 0 )); then
    echo "FAIL: the app did not run for $route ($size)"
    cat "$log"
    return 1
  fi
  if grep -E "$pattern" "$log"; then
    echo "FAIL: QML warnings for $route ($size)"
    return 1
  fi
  echo "ok: $route ($size)"
  rm -rf "$run"/home
}

source "$(dirname "${BASH_SOURCE[0]}")/../smoke-runs.sh"
for size in desktop phone; do
  for route in "${routes[@]}"; do
    smoke_run "$work" run_route "$size" "$route"
  done
done
smoke_wait
exit "$smoke_failed"
