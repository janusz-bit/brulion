#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Tests the UX benchmark's harness (scripts/ux-bench/, docs/UX-BENCHMARK.md) without starting an
# app: it drives the Tauri v2 desktop app through scripts/app-control.sh and names nothing of the
# removed C++/Qt app (build-clang, scripts/dev-build.sh, Qt's environment, brulion-bridge); every
# script parses; and lib/sample-notebook.mjs writes the English sample notebook from
# scripts/ux-bench/lib/sample-notebook-en.json at a given clock — every file of the retired
# demo_vault_files(), the dates filled in, today's
# journal with the items the scenarios aim at; brulion.mjs plays the six agent scenarios (none is
# left out) with the project and the scripted agent in the app's profile; and the scripted agent
# (fake-agent.mjs) answers an Agent Client Protocol session on its own — the explanation, and
# the coding turn that edits the sample repository, asks before it runs the tests and runs them.
# The smoke run of the real app is
# `scripts/ux-bench/run-round.sh --round 0 --out <dir> --apps brulion` (docs/UX-BENCHMARK.md).
# GitHub Actions runs this test in .github/workflows/ux-bench.yml.
#
# Needs bash 4, node, git and python3 (nix develop has them). Usage: tests/scripts/tst_ux_bench.sh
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
check "lib/cdp.mjs strips host Electron/browser env vars in isolatedEnv" \
  node --input-type=module -e "
    const vars = ['ELECTRON_RUN_AS_NODE', 'CHROME_DEVEL_SANDBOX', 'T3_ACP_MCP_NODE', 'BROWSER'];
    for (const v of vars) process.env[v] = '1';
    const { isolatedEnv } = await import('$bench/lib/cdp.mjs');
    const env = isolatedEnv('/tmp/uxb-env-check');
    for (const v of vars) {
      if (v in env) process.exit(1);
    }
  "
# (As a plain path Nix copies the whole checkout into its store, build directories and all.)
check "run-round.sh reads the repository's nixpkgs through git, not by copying the checkout" \
  bash -c "grep -q 'inputs=\"git+file://\$repo\"' '$bench/run-round.sh' && ! grep -q -- '--inputs-from \"path:' '$bench/run-round.sh'"

# The agent scenarios: every one of lib/scenarios.mjs is played by brulion.mjs, none left out.
agent_ids=$(node --input-type=module -e "
  import { SCENARIOS } from '$bench/lib/scenarios.mjs';
  console.log(SCENARIOS.filter((s) => s.group === 'agents' && s.apps.includes('brulion')).map((s) => s.id).join(' '));")
check "lib/scenarios.mjs has six agent scenarios for Brulion: $agent_ids" test "$(wc -w <<< "$agent_ids")" -eq 6
for id in $agent_ids; do
  check "brulion.mjs plays $id" grep -q "scene('$id')" "$bench/brulion.mjs"
done
check "brulion.mjs leaves no scenario out as not ported" bash -c "! grep -qiE 'notPorted|not ported' '$bench/brulion.mjs'"
check "brulion.mjs registers the project in the profile (codeProjects)" grep -q "codeProjects" "$bench/brulion.mjs"
check "brulion.mjs registers the scripted agent in the profile (acpAgents)" grep -q "acpAgents" "$bench/brulion.mjs"
check "brulion.mjs makes the second thread with chat start --project" \
  grep -qE "'start', PROMPT2, '--project'" "$bench/brulion.mjs"
retired_ui=$(grep -nE 'ACP Agents|agents-tabs-bar|acp-agents-panel|acp-agent-tile|acp-start-session-btn|acp-stop-session-btn|acp-working-dir-input|acp-prompt-input|acp-active-session-bar|acp-send-prompt-btn|acp-session-transcript|agents-mobile-projects-btn|agents-code-workspace' \
  "$bench/brulion.mjs" || true)
check "brulion.mjs names none of the retired ACP Agents tab selectors" test -z "$retired_ui"
[[ -z $retired_ui ]] || echo "$retired_ui"
check "brulion.mjs drives the unified React Agents view composer and model picker" \
  bash -c "grep -q 'agents-new-project-thread-btn' '$bench/brulion.mjs' && grep -q 'chat-composer-input' '$bench/brulion.mjs' && grep -q 'agents-model-picker-btn' '$bench/brulion.mjs'"
check "tests/desktop/ux-bench-smoke.test.mjs runs run-round.sh --round 0 --apps brulion" \
  bash -c "test -f '$root/tests/desktop/ux-bench-smoke.test.mjs' && grep -q 'run-round.sh' '$root/tests/desktop/ux-bench-smoke.test.mjs'"

# Every script parses.
for f in "$bench"/*.sh; do
  check "bash -n $(basename "$f")" bash -n "$f"
done
for f in "$bench"/*.mjs "$bench"/lib/*.mjs; do
  check "node --check ${f#"$bench"/}" node --check "$f"
done

tmp=$(mktemp -d)
agent_pid=""
cleanup() {
  [[ -z $agent_pid ]] || kill "$agent_pid" 2> /dev/null || true
  rm -rf "$tmp"
}
trap cleanup EXIT

# The scripted agent, spoken to as an app speaks to it (one JSON-RPC message a line): the lines it
# writes until the answer to request `$1` are left in $agent_out. A permission it asks for is
# allowed once.
repo=$tmp/pantry
cp -r "$bench/sample-repo" "$repo"
coproc AGENT { cd "$repo" && UXB_AGENT_DELAY_MS=0 exec node "$bench/fake-agent.mjs"; }
agent_pid=$AGENT_PID
agent_in=${AGENT[1]}
agent_from=${AGENT[0]}
agent_out=""
agent_until() {
  local line
  agent_out=""
  while IFS= read -r -t 30 line <&"$agent_from"; do
    agent_out+=$line$'\n'
    if [[ $line == *'"method":"session/request_permission"'* ]]; then
      local ask=${line#*\"id\":\"}
      printf '{"jsonrpc":"2.0","id":"%s","result":{"outcome":{"outcome":"selected","optionId":"allow-once"}}}\n' \
        "${ask%%\"*}" >&"$agent_in"
    fi
    [[ $line == *"\"id\":$1,"* ]] && return 0
  done
  return 1
}
say() { printf '%s\n' "$1" >&"$agent_in"; }
say '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}}'
check "fake-agent.mjs answers initialize" agent_until 1
check "it names itself Bench Agent" grep -q '"title":"Bench Agent"' <<< "$agent_out"
say "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"session/new\",\"params\":{\"cwd\":\"$repo\",\"mcpServers\":[]}}"
check "it opens a session" agent_until 2
check "the session is uxb-session-1" grep -q '"sessionId":"uxb-session-1"' <<< "$agent_out"
prompt() {
  say "{\"jsonrpc\":\"2.0\",\"id\":$1,\"method\":\"session/prompt\",\"params\":{\"sessionId\":\"uxb-session-1\",\"prompt\":[{\"type\":\"text\",\"text\":\"$2\"}]}}"
}
prompt 3 "Explain the converter"
check "\"Explain the converter\" ends its turn" agent_until 3
check "its answer is streamed as message chunks" grep -q '"sessionUpdate":"agent_message_chunk"' <<< "$agent_out"
check "the explanation uses no tool" bash -c "! grep -q '\"sessionUpdate\":\"tool_call\"' <<< \"\$1\"" _ "$agent_out"
check "the turn ended (end_turn)" grep -q '"stopReason":"end_turn"' <<< "$agent_out"
prompt 4 "Add tablespoons to the unit converter and run the tests"
check "the coding turn ends" agent_until 4
check "it thinks first" grep -q '"sessionUpdate":"agent_thought_chunk"' <<< "$agent_out"
check "it shows a plan" grep -q '"sessionUpdate":"plan"' <<< "$agent_out"
check "it asks before it runs the tests" grep -q '"method":"session/request_permission"' <<< "$agent_out"
check "the edit carries its diff" grep -q '"type":"diff"' <<< "$agent_out"
check "pantry/units.py has tablespoons now" grep -q '"tbsp": 14.79' "$repo/pantry/units.py"
check "the tests ran and passed" grep -q '"exitCode":0' <<< "$agent_out"
exec {agent_in}>&-
wait "$agent_pid" 2> /dev/null || true
agent_pid=""

# The sample notebook at a fixed clock.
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
