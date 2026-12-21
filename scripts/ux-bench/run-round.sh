#!/usr/bin/env bash
# run-round.sh — one round of the UX benchmark, Brulion vs Obsidian vs T3 Code (docs/UX-BENCHMARK.md):
# the shared content, every scenario on every app in every variant (each run in a private home,
# headless or on its own Xvfb display, never on the user's screen or with the user's data), the
# manifest, and the blind judging packets. The judges (fresh AI agents, docs "Judging") then write
# their votes, and `--aggregate` turns them into the scores.
#
#   scripts/ux-bench/run-round.sh --round 1 [--out DIR] [--apps brulion,obsidian,t3code]
#       [--variants primary|all|<variant>,<variant>…] [--only id,id] [--skip-build] [--release]
#   scripts/ux-bench/run-round.sh --round 1 [--out DIR] --aggregate   # after the judges' votes
#
# DIR defaults to ~/.cache/brulion-ux-bench/round-<N>: work/ (homes, the content), runs/<app>/
# <variant>/<scenario>/ (screenshots, result.json), judging/packets/jNN/, judging/key.json,
# judging/votes/jNN.json (the judges'), results/ (results.md, results.json), manifest.json.
# Brulion is the Tauri v2 desktop app of the working tree, built as the repository says (the web
# frontend, then `src-tauri`'s `brulion` with tauri/custom-protocol, and `brulion-cli`; --release
# for a release build) and run aside by scripts/app-control.sh, one instance at a time.
# Environment: BRULION_BIN / BRULION_CLI (the app and brulion-cli: default the build's), T3CODE_BIN
# (default: the newest installed /nix/store/*-t3code-<version>/bin/t3), UXB_NOW (the notes' clock,
# default today 10:00), UXB_AGENT_DELAY_MS (220), UXB_SEED (1, the packets' draw), CARGO_BUILD_JOBS.
# Runs inside `nix develop` (re-executes itself there); the tools come from the repository's nixpkgs
# (Obsidian is unfree: NIXPKGS_ALLOW_UNFREE=1 with --impure).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"

if [[ -z "${IN_NIX_SHELL:-}" && "${UXB_NO_NIX:-0}" != 1 ]] && command -v nix > /dev/null 2>&1; then
  exec nix develop "path:$repo" -c "$0" "$@"
fi

round=""; out=""; apps="brulion,obsidian,t3code"; variants=primary; only=""; build=1; aggregate=0; profile=debug
while [[ $# -gt 0 ]]; do
  case "$1" in
    --round) round="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --apps) apps="$2"; shift 2 ;;
    --variants) variants="$2"; shift 2 ;;
    --only) only="$2"; shift 2 ;;
    --skip-build) build=0; shift ;;
    --release) profile=release; shift ;;
    --aggregate) aggregate=1; shift ;;
    *) sed -n '2,25p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
  esac
done
[[ -n "$round" ]] || { echo "run-round: --round is required" >&2; exit 2; }
out="${out:-${XDG_CACHE_HOME:-$HOME/.cache}/brulion-ux-bench/round-$round}"
mkdir -p "$out/logs"
out="$(cd "$out" && pwd)"
# One clock for the whole round (the notes' "today", Obsidian's shifted clock).
export UXB_NOW="${UXB_NOW:-$(date +%F) 10:00}"

# Tools from the repository's nixpkgs: its flake.lock, read through git where the repository is a
# checkout — as a plain path Nix first copies the whole folder into its store, the build
# directories (tens of gigabytes after a build) with it.
has_nix=0
[[ "${UXB_NO_NIX:-0}" != 1 ]] && command -v nix > /dev/null 2>&1 && has_nix=1
inputs="path:$repo"
git -C "$repo" rev-parse --is-inside-work-tree > /dev/null 2>&1 && inputs="git+file://$repo"
nixbuild() { nix build --no-link --print-out-paths --inputs-from "$inputs" "$@"; }
if [[ $has_nix == 1 ]]; then
  node="$(nixbuild nixpkgs#nodejs_22)/bin/node"
  magick="$(nixbuild nixpkgs#imagemagick | head -1)/bin/magick"
  font="$(nixbuild nixpkgs#dejavu_fonts | head -1)/share/fonts/truetype/DejaVuSans.ttf"
else
  node="$(command -v node || true)"
  [[ -n "$node" ]] || { echo "run-round: node (22 or newer) is not on PATH" >&2; exit 2; }
  magick="$(command -v magick || command -v convert || true)"
  font=""
fi

if [[ $aggregate == 1 ]]; then
  "$node" "$here/aggregate.mjs" --runs "$out/runs" --key "$out/judging/key.json" --votes "$out/judging/votes" --out "$out/results"
  exit 0
fi

tool_path=""
if [[ $has_nix == 1 ]]; then
  for p in $(nixbuild nixpkgs#git nixpkgs#python3 nixpkgs#bashInteractive nixpkgs#coreutils nixpkgs#procps \
    nixpkgs#findutils nixpkgs#gnugrep nixpkgs#gnused nixpkgs#which nixpkgs#ripgrep); do
    [[ -d "$p/bin" ]] && tool_path="${tool_path:+$tool_path:}$p/bin"
  done
else
  for tool in git python3 bash; do
    command -v "$tool" > /dev/null 2>&1 || { echo "run-round: $tool is not on PATH" >&2; exit 2; }
  done
fi
export UXB_TOOL_PATH="$tool_path"

if [[ ",$apps," == *,obsidian,* ]]; then
  [[ $has_nix == 1 ]] || { echo "run-round: obsidian requires Nix" >&2; exit 2; }
  obsidian="$(NIXPKGS_ALLOW_UNFREE=1 nix build --impure --no-link --print-out-paths --inputs-from "$inputs" nixpkgs#obsidian)/bin/obsidian"
  xvfb_run="$(nixbuild nixpkgs#xvfb-run)/bin/xvfb-run"
fi
if [[ ",$apps," == *,t3code,* ]]; then
  [[ $has_nix == 1 ]] || { echo "run-round: t3code requires Nix" >&2; exit 2; }
  browsers="$(nixbuild nixpkgs#playwright-driver.browsers)"
  chrome="$(find -L "$browsers" -maxdepth 3 -type f -name chrome-headless-shell | head -1)"
  t3="${T3CODE_BIN:-}"
  if [[ -z "$t3" ]]; then
    t3="$(ls -d /nix/store/*-t3code-[0-9]*/bin/t3 2>/dev/null | sed -E 's#^(.*-t3code-([0-9.]+)/bin/t3)$#\2 \1#' | sort -V | tail -1 | cut -d' ' -f2)"
  fi
  [[ -x "$t3" ]] || { echo "run-round: no installed T3 Code (set T3CODE_BIN)" >&2; exit 1; }
fi

# Brulion: the Tauri v2 desktop app and brulion-cli, built as the repository says (CLAUDE.md
# "Commands & verification"); the app embeds web/dist.
bin="${BRULION_BIN:-$repo/src-tauri/target/$profile/brulion}"
cli="${BRULION_CLI:-$repo/rust/target/$profile/brulion-cli-rs}"
if [[ ",$apps," == *,brulion,* ]]; then
  if [[ $build == 1 ]]; then
    cargo_profile=()
    [[ $profile == release ]] && cargo_profile=(--release)
    {
      npm --prefix "$repo/web" ci &&
        npm --prefix "$repo/web" run build &&
        (cd "$repo/src-tauri" && cargo build --locked "${cargo_profile[@]}" --bin brulion --features tauri/custom-protocol) &&
        (cd "$repo/rust" && cargo build --locked "${cargo_profile[@]}" -p brulion-cli)
    } > "$out/logs/build.log" 2>&1 || { tail -30 "$out/logs/build.log" >&2; exit 1; }
  fi
  [[ -x "$bin" ]] || { echo "run-round: no app at $bin (build it, or drop --skip-build)" >&2; exit 1; }
  [[ -x "$cli" ]] || { echo "run-round: no brulion-cli at $cli (build it, or drop --skip-build)" >&2; exit 1; }
fi

NODE="$node" "$here/prepare.sh" "$out/work" 2> "$out/logs/prepare.log"

case "$variants" in
  primary) brulion_variants="desktop-dark-new phone-dark-new"; other_variants="desktop-dark phone-dark" ;;
  all) brulion_variants="desktop-dark-new phone-dark-new desktop-light-new phone-light-new"
       other_variants="desktop-dark phone-dark desktop-light phone-light" ;;
  # A list of Brulion's variants (a fix stream's subset: phone-dark-new,phone-light-new); the other
  # apps run the same forms and themes.
  *-*) brulion_variants="${variants//,/ }"
       other_variants="$(for v in $brulion_variants; do echo "${v%-new}"; done | sort -u | tr '\n' ' ')" ;;
  *) echo "run-round: --variants primary|all|<variant>,<variant>…" >&2; exit 2 ;;
esac
only_args=()
[[ -n "$only" ]] && only_args=(--only "$only")

# Brulion's app-control instances (brulion.mjs: one per variant) never outlive the round.
cleanup() {
  for name in uxb-dd uxb-dl uxb-pd uxb-pl; do
    "$repo/scripts/app-control.sh" down --name "$name" > /dev/null 2>&1 || true
  done
}
trap cleanup EXIT

# The three apps run side by side (each its own processes, homes and displays); their scenarios one
# after another.
pids=()
if [[ ",$apps," == *,brulion,* ]]; then
  ( rc=0
    for v in $brulion_variants; do
      "$node" "$here/brulion.mjs" --work "$out/work" --out "$out/runs" --variant "$v" --bin "$bin" --cli "$cli" \
        --node "$node" "${only_args[@]}" || rc=1
    done
    exit "$rc" ) > "$out/logs/brulion.log" 2>&1 &
  pids+=($!)
fi
if [[ ",$apps," == *,obsidian,* ]]; then
  ( rc=0
    for v in $other_variants; do
      "$node" "$here/obsidian.mjs" --work "$out/work" --out "$out/runs" --variant "$v" --obsidian "$obsidian" \
        --xvfb-run "$xvfb_run" "${only_args[@]}" || rc=1
    done
    exit "$rc" ) > "$out/logs/obsidian.log" 2>&1 &
  pids+=($!)
fi
if [[ ",$apps," == *,t3code,* ]]; then
  ( rc=0
    for v in $other_variants; do
      [[ "$v" == phone-light ]] && continue
      "$node" "$here/t3code.mjs" --work "$out/work" --out "$out/runs" --variant "$v" --t3 "$t3" --chromium "$chrome" \
        --node "$node" --tool-path "$tool_path" "${only_args[@]}" || rc=1
    done
    exit "$rc" ) > "$out/logs/t3code.log" 2>&1 &
  pids+=($!)
fi
failed=0
for p in "${pids[@]}"; do wait "$p" || failed=1; done
# (A partial run, `--apps brulion`, has no log of the others: not a failure.)
cat "$out"/logs/{brulion,obsidian,t3code}.log 2>/dev/null | grep -v '^\s*$' | tail -80 || true

# Every requested scenario run must have finished with status "ok".
"$node" -e '
const [runsDir, appsCsv, brulionVars, otherVars, onlyCsv] = process.argv.slice(1);
const fs = require("node:fs");
const path = require("node:path");
const apps = appsCsv.split(",").filter(Boolean);
const only = onlyCsv ? new Set(onlyCsv.split(",").filter(Boolean)) : null;
let bad = 0;
let seen = 0;
for (const app of apps) {
  const vars = (app === "brulion" ? brulionVars : otherVars).trim().split(/\s+/).filter(Boolean);
  for (const v of vars) {
    if (app === "t3code" && v === "phone-light") continue;
    const vdir = path.join(runsDir, app, v);
    if (!fs.existsSync(vdir)) {
      if (!only) { console.error(`run-round: missing ${app}/${v}`); bad++; }
      continue;
    }
    for (const sc of fs.readdirSync(vdir).sort()) {
      if (only && !only.has(sc)) continue;
      const rf = path.join(vdir, sc, "result.json");
      if (!fs.existsSync(rf)) continue;
      seen++;
      const r = JSON.parse(fs.readFileSync(rf, "utf8"));
      if (r.status !== "ok") {
        const msg = String(r.error || "status=" + r.status).split("\n")[0];
        console.error(`run-round: FAILED ${app}/${v}/${sc}: ${msg}`);
        bad++;
      }
    }
  }
}
if (seen === 0 || bad > 0) process.exit(1);
' "$out/runs" "$apps" "$brulion_variants" "$other_variants" "$only" || failed=1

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
font_args=()
[[ -n "$font" ]] && font_args=(--font "$font")
"$node" "$here/pack.mjs" --runs "$out/runs" --out "$out/judging/packets" --key "$out/judging/key.json" \
  --magick "${magick:-magick}" "${font_args[@]}" --seed "${UXB_SEED:-1}"
mkdir -p "$out/judging/votes"
echo "run-round: round $round in $out — judge the packets (docs/UX-BENCHMARK.md \"Judging\"), then --aggregate"
exit "$failed"
