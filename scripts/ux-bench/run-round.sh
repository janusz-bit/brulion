#!/usr/bin/env bash
# run-round.sh — one round of the UX benchmark, Brulion vs Obsidian vs T3 Code (docs/UX-BENCHMARK.md):
# the shared content, every scenario on every app in every variant (each run in a private home,
# offscreen or on its own Xvfb display, never on the user's screen or with the user's data), the
# manifest, and the blind judging packets. The judges (fresh AI agents, docs "Judging") then write
# their votes, and `--aggregate` turns them into the scores.
#
#   scripts/ux-bench/run-round.sh --round 1 [--out DIR] [--apps brulion,obsidian,t3code]
#       [--variants primary|all|<variant>,<variant>…] [--only id,id] [--skip-build]
#   scripts/ux-bench/run-round.sh --round 1 [--out DIR] --aggregate   # after the judges' votes
#
# DIR defaults to ~/.cache/brulion-ux-bench/round-<N>: work/ (homes, the content), runs/<app>/
# <variant>/<scenario>/ (screenshots, result.json), judging/packets/jNN/, judging/key.json,
# judging/votes/jNN.json (the judges'), results/ (results.md, results.json), manifest.json.
# Environment: BRULION_BUILD_DIR (build-clang), T3CODE_BIN (default: the newest installed
# /nix/store/*-t3code-<version>/bin/t3), UXB_AGENT_DELAY_MS (220), UXB_SEED (1, the packets' draw).
# Runs inside `nix develop` (re-executes itself there); the tools come from the repository's nixpkgs
# (Obsidian is unfree: NIXPKGS_ALLOW_UNFREE=1 with --impure).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"

if [[ -z "${IN_NIX_SHELL:-}" ]]; then
  exec nix develop "path:$repo" -c "$0" "$@"
fi

round=""; out=""; apps="brulion,obsidian,t3code"; variants=primary; only=""; build=1; aggregate=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --round) round="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --apps) apps="$2"; shift 2 ;;
    --variants) variants="$2"; shift 2 ;;
    --only) only="$2"; shift 2 ;;
    --skip-build) build=0; shift ;;
    --aggregate) aggregate=1; shift ;;
    *) sed -n '2,22p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
  esac
done
[[ -n "$round" ]] || { echo "run-round: --round is required" >&2; exit 2; }
out="${out:-${XDG_CACHE_HOME:-$HOME/.cache}/brulion-ux-bench/round-$round}"
mkdir -p "$out/logs"
out="$(cd "$out" && pwd)"
build_dir="${BRULION_BUILD_DIR:-$repo/build-clang}"

# Tools from the repository's nixpkgs.
nixbuild() { nix build --no-link --print-out-paths --inputs-from "path:$repo" "$@"; }
node="$(nixbuild nixpkgs#nodejs_22)/bin/node"
magick="$(nixbuild nixpkgs#imagemagick | head -1)/bin/magick"
font="$(nixbuild nixpkgs#dejavu_fonts | head -1)/share/fonts/truetype/DejaVuSans.ttf"

if [[ $aggregate == 1 ]]; then
  "$node" "$here/aggregate.mjs" --runs "$out/runs" --key "$out/judging/key.json" --votes "$out/judging/votes" --out "$out/results"
  exit 0
fi

tool_path=""
for p in $(nixbuild nixpkgs#git nixpkgs#python3 nixpkgs#bashInteractive nixpkgs#coreutils nixpkgs#procps \
  nixpkgs#findutils nixpkgs#gnugrep nixpkgs#gnused nixpkgs#which nixpkgs#ripgrep); do
  [[ -d "$p/bin" ]] && tool_path="${tool_path:+$tool_path:}$p/bin"
done
export UXB_TOOL_PATH="$tool_path"

if [[ ",$apps," == *,obsidian,* ]]; then
  obsidian="$(NIXPKGS_ALLOW_UNFREE=1 nix build --impure --no-link --print-out-paths --inputs-from "path:$repo" nixpkgs#obsidian)/bin/obsidian"
  xvfb_run="$(nixbuild nixpkgs#xvfb-run)/bin/xvfb-run"
fi
if [[ ",$apps," == *,t3code,* ]]; then
  browsers="$(nixbuild nixpkgs#playwright-driver.browsers)"
  chrome="$(find -L "$browsers" -maxdepth 3 -type f -name chrome-headless-shell | head -1)"
  t3="${T3CODE_BIN:-}"
  if [[ -z "$t3" ]]; then
    t3="$(ls -d /nix/store/*-t3code-[0-9]*/bin/t3 2>/dev/null | sed -E 's#^(.*-t3code-([0-9.]+)/bin/t3)$#\2 \1#' | sort -V | tail -1 | cut -d' ' -f2)"
  fi
  [[ -x "$t3" ]] || { echo "run-round: no installed T3 Code (set T3CODE_BIN)" >&2; exit 1; }
fi

# Brulion, built as the repository says (Clang, build-clang, 16 jobs).
if [[ ",$apps," == *,brulion,* || ! -x "$build_dir/src/app/brulion" ]]; then
  if [[ $build == 1 ]]; then
    BRULION_CLANG=1 BUILD_DIR="$(basename "$build_dir")" JOBS="${JOBS:-16}" "$repo/scripts/dev-build.sh" brulion brulion-cli \
      > "$out/logs/build.log" 2>&1 || { tail -30 "$out/logs/build.log" >&2; exit 1; }
  fi
fi
bin="$build_dir/src/app/brulion"
cli="$build_dir/src/cli/brulion-cli"

BRULION_BIN="$bin" "$here/prepare.sh" "$out/work" 2> "$out/logs/prepare.log"

case "$variants" in
  primary) brulion_variants="desktop-dark-new phone-dark-new"; other_variants="desktop-dark phone-dark" ;;
  all) brulion_variants="desktop-dark-new phone-dark-new desktop-light-new phone-light-new desktop-dark-old"
       other_variants="desktop-dark phone-dark desktop-light phone-light" ;;
  # A list of Brulion's variants (a fix stream's subset: phone-dark-new,phone-light-new); the other
  # apps run the same forms and themes.
  *-*) brulion_variants="${variants//,/ }"
       other_variants="$(for v in $brulion_variants; do echo "${v%-new}" | sed 's/-old$//'; done | sort -u | tr '\n' ' ')" ;;
  *) echo "run-round: --variants primary|all|<variant>,<variant>…" >&2; exit 2 ;;
esac
only_args=()
[[ -n "$only" ]] && only_args=(--only "$only")
export UXB_RUNTIME_PARENT="${UXB_RUNTIME_PARENT:-/tmp}"

# The three apps run side by side (each its own processes, homes and displays); their scenarios one
# after another.
pids=()
if [[ ",$apps," == *,brulion,* ]]; then
  ( for v in $brulion_variants; do
      "$node" "$here/brulion.mjs" --work "$out/work" --out "$out/runs" --variant "$v" --bin "$bin" --cli "$cli" \
        --node "$node" "${only_args[@]}"
    done ) > "$out/logs/brulion.log" 2>&1 &
  pids+=($!)
fi
if [[ ",$apps," == *,obsidian,* ]]; then
  ( for v in $other_variants; do
      "$node" "$here/obsidian.mjs" --work "$out/work" --out "$out/runs" --variant "$v" --obsidian "$obsidian" \
        --xvfb-run "$xvfb_run" "${only_args[@]}"
    done ) > "$out/logs/obsidian.log" 2>&1 &
  pids+=($!)
fi
if [[ ",$apps," == *,t3code,* ]]; then
  ( for v in $other_variants; do
      [[ "$v" == phone-light ]] && continue
      "$node" "$here/t3code.mjs" --work "$out/work" --out "$out/runs" --variant "$v" --t3 "$t3" --chromium "$chrome" \
        --node "$node" --tool-path "$tool_path" "${only_args[@]}"
    done ) > "$out/logs/t3code.log" 2>&1 &
  pids+=($!)
fi
failed=0
for p in "${pids[@]}"; do wait "$p" || failed=1; done
cat "$out"/logs/{brulion,obsidian,t3code}.log 2>/dev/null | grep -v '^\s*$' | tail -80

# The manifest: what ran, which versions, the content's hashes.
rev="$(git -C "$repo" rev-parse HEAD 2>/dev/null || echo unknown)"
dirty="$(git -C "$repo" status --porcelain 2>/dev/null | grep -qv '^??' && echo true || echo false)"
"$node" -e '
const [out, rev, dirty, t3, obsidian, chrome] = process.argv.slice(1);
const fs = require("node:fs");
const ver = (p, re) => { const m = (p || "").match(re); return m ? m[1] : null; };
// (A partial run — `--apps brulion --only …`, a re-run before judging — keeps the versions of the
// apps it did not start: round 6 lost them once.)
let old = {};
try { old = JSON.parse(fs.readFileSync(out + "/manifest.json", "utf8")); } catch {}
fs.writeFileSync(out + "/manifest.json", JSON.stringify({
  date: new Date().toISOString(), brulion: { rev, dirty: dirty === "true" },
  obsidian: ver(obsidian, /obsidian-([\d.]+)/) ?? old.obsidian ?? null, t3code: ver(t3, /t3code-([\d.]+)/) ?? old.t3code ?? null,
  chrome: ver(chrome, /headless_shell-(\d+)/) ?? old.chrome ?? null,
  content: fs.readFileSync(out + "/work/content.sha256", "utf8").split("\n").filter(Boolean).length + " files",
}, null, 2) + "\n");' "$out" "$rev" "$dirty" "${t3:-}" "${obsidian:-}" "${chrome:-}"

# The judging packets (blind: A/B/C drawn per judge and scenario).
"$node" "$here/pack.mjs" --runs "$out/runs" --out "$out/judging/packets" --key "$out/judging/key.json" \
  --magick "$magick" --font "$font" --seed "${UXB_SEED:-1}"
mkdir -p "$out/judging/votes"
echo "run-round: round $round in $out — judge the packets (docs/UX-BENCHMARK.md \"Judging\"), then --aggregate"
exit "$failed"
