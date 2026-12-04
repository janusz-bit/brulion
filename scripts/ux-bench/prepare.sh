#!/usr/bin/env bash
# prepare.sh <work-dir> — the UX benchmark's shared content (docs/UX-BENCHMARK.md "Content"), made
# once per round and copied fresh for every scenario run:
#
#   <work>/notebook-pristine/Sample     Brulion's English sample notebook, seeded by the app itself
#                                       (--demo --sample-language en) at the round's clock
#   <work>/notebook-obsidian/Sample     the same notes as plain Markdown for Obsidian: no .brulion/,
#                                       an .obsidian/ with daily notes in journals/ (YYYY-MM-DD) and the
#                                       sample's journal template — Obsidian's core settings otherwise
#   <work>/repo-pristine/pantry         the sample repository (scripts/ux-bench/sample-repo) as a git
#                                       repository with one commit of a fixed author and date
#   <work>/content.sha256               the notes' and the repository's hashes (both apps start from
#                                       byte-identical files)
#
# Environment: BRULION_BIN (the app), UXB_NOW (the clock, "2026-12-04 10:00"). Run inside
# `nix develop` (the app's Qt plugins). An existing pristine notebook of the same clock is reused.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
work="${1:?usage: prepare.sh <work-dir>}"
bin="${BRULION_BIN:-$repo/build-clang/src/app/brulion}"
now="${UXB_NOW:-2026-12-04 10:00}"
mkdir -p "$work"
work="$(cd "$work" && pwd)"
pristine="$work/notebook-pristine/Sample"

if [[ -d "$pristine" && "$(cat "$work/notebook-pristine/now" 2>/dev/null)" == "$now" ]]; then
  echo "prepare: reusing $pristine" >&2
else
  rm -rf "$work/notebook-pristine"
  mkdir -p "$work/notebook-pristine"
  seed="$(mktemp -d "$work/seed-home.XXXXXX")"
  env -u WAYLAND_DISPLAY -u DISPLAY TZ=Europe/Warsaw QML_DISABLE_DISK_CACHE=1 QT_QPA_PLATFORM=offscreen \
    QT_QUICK_BACKEND=software HOME="$seed" XDG_CONFIG_HOME="$seed/config" XDG_DATA_HOME="$seed/data" \
    XDG_CACHE_HOME="$seed/cache" XDG_STATE_HOME="$seed/state" XDG_RUNTIME_DIR="$seed" \
    "$bin" --demo --sample-language en --vault "$pristine" --no-single-instance --size 1440x900 --locale en \
    --now "$now" --delay 800 --screenshot "$work/notebook-pristine/seed.png" >"$work/notebook-pristine/seed.log" 2>&1 || {
      echo "prepare: seeding the sample notebook failed:" >&2
      cat "$work/notebook-pristine/seed.log" >&2
      exit 1
    }
  rm -rf "$seed"
  [[ -f "$pristine/journals/${now%% *}.md" ]] || { echo "prepare: no journal for ${now%% *} in the seed" >&2; exit 1; }
  echo "$now" > "$work/notebook-pristine/now"
fi

# Obsidian's copy: the notes only, Obsidian's own settings for daily notes.
rm -rf "$work/notebook-obsidian"
mkdir -p "$work/notebook-obsidian"
cp -a "$pristine" "$work/notebook-obsidian/"
rm -rf "$work/notebook-obsidian/Sample/.brulion"
mkdir -p "$work/notebook-obsidian/Sample/.obsidian"
cat > "$work/notebook-obsidian/Sample/.obsidian/daily-notes.json" <<'EOF'
{
  "folder": "journals",
  "format": "YYYY-MM-DD",
  "template": "templates/journal"
}
EOF

# The sample repository: one commit, fixed author and date (the same hashes every round).
rm -rf "$work/repo-pristine"
mkdir -p "$work/repo-pristine/pantry"
cp -a "$here/sample-repo/." "$work/repo-pristine/pantry/"
find "$work/repo-pristine/pantry" -name __pycache__ -prune -exec rm -rf {} +
(
  cd "$work/repo-pristine/pantry"
  export GIT_AUTHOR_NAME="Bench" GIT_AUTHOR_EMAIL="bench@example.invalid" GIT_COMMITTER_NAME="Bench"
  export GIT_COMMITTER_EMAIL="bench@example.invalid" GIT_AUTHOR_DATE="2026-12-01T09:00:00+01:00"
  export GIT_COMMITTER_DATE="2026-12-01T09:00:00+01:00" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
  git init -q -b main
  git add -A
  git commit -q -m "Pantry: units and scaling"
)

(
  cd "$work"
  find notebook-pristine/Sample -type f ! -path '*/.brulion/*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
  find repo-pristine/pantry -type f ! -path '*/.git/*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
) > "$work/content.sha256"
echo "prepare: $(wc -l < "$work/content.sha256") files in $work" >&2

# The terminals' shell (both apps start $SHELL): bash without the machine's or the user's startup
# files, so a screenshot shows the same plain prompt everywhere and nothing of this computer.
cat > "$work/bench-shell" <<'EOF2'
#!/usr/bin/env bash
export PS1='\W \$ ' HISTFILE=/dev/null
exec bash --noprofile --norc -i
EOF2
chmod +x "$work/bench-shell"
