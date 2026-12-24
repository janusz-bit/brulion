#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# End-to-end tests of the real desktop app (tests/desktop: Node's own test runner, no npm
# packages): the built Tauri binary is started with a profile and a notebook of its own and
# driven through its remote control (docs/TAURI.md "Testing the real app"). GitHub Actions runs
# them on Linux, macOS and Windows in .github/workflows/desktop-e2e.yml.
#
# Usage:
#   scripts/desktop-test.sh [--app FILE] [--cli FILE] [--tcp] [--artifacts DIR] [--screen WxH]
#                           [-- <node --test arguments>]
#
#   --app FILE        the app's binary (default: src-tauri/target/debug/brulion[.exe]; build it
#                     with `npm --prefix web run build` and
#                     `(cd src-tauri && cargo build --bin brulion --features tauri/custom-protocol)`)
#   --cli FILE        brulion-cli, for the tests that drive the app through it (Linux, macOS;
#                     default: rust/target/{release,debug}/brulion-cli-rs when built; without one
#                     those tests are skipped)
#   --tcp             reach the app through the loopback port of a build with the `e2e` feature
#                     (`--features tauri/custom-protocol,e2e`) instead of its socket — what
#                     Windows, which has no socket, always does
#   --artifacts DIR   where a failed test leaves the window's picture, the app's state and its
#                     output (default: tests/desktop/artifacts)
#   --screen WxH      Linux: the display's size (default: 1280x800). With it the app's windows are
#                     no larger than macOS leaves them on such a screen, clear of its menu bar and
#                     the Dock: 1024x768, the screen of GitHub's Macs, gives at most 1024x656
#   -- …              passed to `node --test` (e.g. -- --test-name-pattern 'journal')
#
# Linux: the app gets a display nobody sees (Xvfb) and a session bus of its own
# (dbus-run-session), so it never opens on your screen, never meets a Brulion you are running
# and never shows you a notification. Both come with `nix develop`. Windows cannot give the app
# another profile: there the tests empty the account's real one and refuse to run unless CI or
# BRULION_E2E_REAL_PROFILE=1 says that this is wanted.
# The exit code is the test runner's.
set -euo pipefail
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
root=$(cd "$(dirname "$script")/.." && pwd)

app=""
cli=""
artifacts="$root/tests/desktop/artifacts"
screen=""
node_args=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --app | --cli | --artifacts | --screen)
      [[ $# -ge 2 ]] || { echo "desktop-test: $1 requires an argument" >&2; exit 2; }
      case "$1" in
        --app) app="$2" ;;
        --cli) cli="$2" ;;
        --artifacts) artifacts="$2" ;;
        --screen) screen="$2" ;;
      esac
      shift 2
      ;;
    --tcp) export BRULION_E2E_TRANSPORT=tcp; shift ;;
    --) shift; node_args=("$@"); break ;;
    -h | --help) awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$script"; exit 0 ;;
    *) echo "desktop-test: unknown option $1" >&2; exit 2 ;;
  esac
done

if [[ -n $screen ]]; then
  [[ $screen =~ ^[1-9][0-9]{2,4}x[1-9][0-9]{2,4}$ ]] || { echo "desktop-test: --screen takes WIDTHxHEIGHT, not $screen" >&2; exit 2; }
  [[ $(uname -s) == Linux ]] || { echo "desktop-test: --screen is for Linux (Xvfb); here the screen is the machine's own" >&2; exit 2; }
  # What tests/desktop/lib/app.mjs keeps the app's windows inside.
  export BRULION_E2E_SCREEN=$screen
fi

command -v node > /dev/null || { echo "desktop-test: node (22 or newer) is not on PATH" >&2; exit 2; }

# A folder's full path as a program of this system reads it (Git Bash's own paths mean nothing
# to node on Windows: `pwd -W` gives the drive's).
full_path() {
  (cd "$1" && { pwd -W 2> /dev/null || pwd; })
}

if [[ -n $app ]]; then
  BRULION_APP=$(full_path "$(dirname "$app")")/$(basename "$app")
  export BRULION_APP
fi
if [[ -z $cli ]]; then
  for candidate in \
    "$root/rust/target/release/brulion-cli-rs.exe" \
    "$root/rust/target/release/brulion-cli-rs" \
    "$root/rust/target/debug/brulion-cli-rs.exe" \
    "$root/rust/target/debug/brulion-cli-rs"; do
    if [[ -x $candidate ]]; then
      cli=$candidate
      break
    fi
  done
fi
if [[ -n $cli ]]; then
  BRULION_CLI=$(full_path "$(dirname "$cli")")/$(basename "$cli")
  export BRULION_CLI
fi
mkdir -p "$artifacts"
BRULION_E2E_ARTIFACTS=$(full_path "$artifacts")
export BRULION_E2E_ARTIFACTS

# (`${a[@]+"${a[@]}"}`: an empty array is "unbound" to the bash 3.2 of macOS.)
run=(node --test --test-concurrency=1 --test-reporter=spec ${node_args[@]+"${node_args[@]}"})
cd "$root/tests/desktop"

if [[ $(uname -s) != Linux ]]; then
  exec "${run[@]}"
fi

for tool in Xvfb dbus-run-session; do
  command -v "$tool" > /dev/null || {
    echo "desktop-test: $tool is not on PATH (nix develop has it; Debian/Ubuntu: apt install xvfb dbus-daemon)" >&2
    exit 2
  }
done

work=$(mktemp -d)
xvfb_pid=""
cleanup() {
  if [[ -n $xvfb_pid ]]; then
    kill "$xvfb_pid" 2> /dev/null || true
    wait "$xvfb_pid" 2> /dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

# Xvfb picks a free display itself and writes its number to the file. 96 dpi: one pixel of the
# page is one pixel of the window (Xvfb's own default makes WebKitGTK zoom the page by 4 %).
Xvfb -displayfd 3 -screen 0 "${screen:-1280x800}x24" -dpi 96 -nolisten tcp -noreset 3> "$work/display" 2> "$work/xvfb.log" &
xvfb_pid=$!
for _ in $(seq 100); do
  [[ -s $work/display ]] && break
  kill -0 "$xvfb_pid" 2> /dev/null || { cat "$work/xvfb.log" >&2; echo "desktop-test: Xvfb did not start" >&2; exit 2; }
  sleep 0.1
done
[[ -s $work/display ]] || { echo "desktop-test: Xvfb gave no display" >&2; exit 2; }

export DISPLAY=":$(tr -d '[:space:]' < "$work/display")"
# What tests/desktop/lib/app.mjs checks before it starts the app on Linux.
export BRULION_E2E_DISPLAY=$DISPLAY
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS

# Xvfb initializes the pointer at the display center (640, 400), which lands inside the 1200x800
# window and can trigger spurious hover previews over controls when a painted window maps under it.
# Park the pointer in the unused right margin before starting tests.
node --input-type=module -e "
  import { X11Client } from './lib/x11.mjs';
  const x11 = await X11Client.connect();
  try {
    await x11.warpPointer(Math.max(0, x11.width - 1), 0);
  } finally {
    x11.close();
  }
"

# (The session bus and the desktop portal it starts log every service they wake: not the tests'.)
status=0
dbus-run-session -- "${run[@]}" 2> >(grep -v -E '^dbus-daemon\[|xdg-desktop-portal|^$' >&2) || status=$?
exit "$status"
