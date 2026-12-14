#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# (The checks run through wait_for, which shellcheck cannot follow.)
# shellcheck disable=SC2329
#
# Real two-instance Syncthing conflict-merge integration test (via PATH or
# `nix build nixpkgs#syncthing`) with pure-Rust `brulion-sync` + `brulion-drawing` +
# `brulion-cli-rs`.
#
# Starts two isolated Syncthing daemons over 127.0.0.1 (no discovery, no relays, no NAT, isolated
# HOME/XDG dirs), syncs a Brulion SVG drawing, an Obsidian `.excalidraw.md` drawing, and a Polish
# UTF-8 Markdown note (`ąćęłńóśźż` / `ĄĆĘŁŃÓŚŹŻ`), pauses both peers, mutates all three files on
# both sides, resumes until real `*.sync-conflict-*` copies appear on both devices, verifies
# `SyncthingClient` against the live REST API, and merges all three conflicts on both devices A
# and B.
#
# Usage:
#   scripts/syncthing-conflict-test.sh
#   BRULION_CLI_BIN=/path/to/brulion-cli-rs scripts/syncthing-conflict-test.sh
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"
drawings="$repo_root/tests/data/drawing"

for tool in curl python3 cargo; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "syncthing-conflict-test: missing required tool '$tool' (run inside 'nix develop' or install via scripts/rust-setup.sh)" >&2
    exit 2
  fi
done

resolve_syncthing() {
  if command -v syncthing >/dev/null 2>&1; then
    command -v syncthing
    return 0
  fi
  if command -v nix >/dev/null 2>&1; then
    local out
    out="$(nix build --no-link --print-out-paths --inputs-from "$repo_root" nixpkgs#syncthing 2>/dev/null \
      || nix build --no-link --print-out-paths nixpkgs#syncthing)"
    if [[ -x "$out/bin/syncthing" ]]; then
      printf '%s\n' "$out/bin/syncthing"
      return 0
    fi
  fi
  echo "syncthing-conflict-test: 'syncthing' not found on PATH and could not be fetched via nix" >&2
  exit 2
}

syncthing_bin="$(resolve_syncthing)"

work="$(mktemp -d "${TMPDIR:-/tmp}/brulion-syncthing-XXXXXX")"
pids=()
has_setsid=0
if command -v setsid >/dev/null 2>&1; then
  has_setsid=1
fi
kill_group() {
  local sig="$1" pid="$2"
  if [[ "$has_setsid" -eq 1 ]]; then
    kill "-$sig" -- "-$pid" 2>/dev/null || true
  fi
  kill "-$sig" "$pid" 2>/dev/null || true
}
group_alive() {
  local pid="$1"
  if [[ "$has_setsid" -eq 1 ]]; then
    kill -0 -- "-$pid" 2>/dev/null && return 0
  fi
  kill -0 "$pid" 2>/dev/null
}
cleanup() {
  local rc=$?
  # Ask both Syncthing daemons to shut down cleanly via REST API if already configured.
  if [[ -n "${gui_a:-}" && -n "${key_a:-}" ]]; then
    curl -sf --max-time 2 -X POST -H "X-API-Key: $key_a" \
      "http://127.0.0.1:$gui_a/rest/system/shutdown" >/dev/null 2>&1 || true
  fi
  if [[ -n "${gui_b:-}" && -n "${key_b:-}" ]]; then
    curl -sf --max-time 2 -X POST -H "X-API-Key: $key_b" \
      "http://127.0.0.1:$gui_b/rest/system/shutdown" >/dev/null 2>&1 || true
  fi
  for pid in "${pids[@]}"; do
    kill_group TERM "$pid"
  done
  for _ in $(seq 1 50); do
    local any=0
    for pid in "${pids[@]}"; do
      if group_alive "$pid"; then
        any=1
        break
      fi
    done
    [[ "$any" -eq 0 ]] && break
    sleep 0.1
  done
  for pid in "${pids[@]}"; do
    if group_alive "$pid"; then
      kill_group KILL "$pid"
    fi
    wait "$pid" 2>/dev/null || true
  done
  if command -v pkill >/dev/null 2>&1; then
    pkill -KILL -f -- "--home=$work/" 2>/dev/null || true
  fi
  for _ in $(seq 1 20); do
    local any=0
    for pid in "${pids[@]}"; do
      if group_alive "$pid"; then
        any=1
        break
      fi
    done
    [[ "$any" -eq 0 ]] && break
    sleep 0.1
  done
  rm -rf "$work"
  exit "$rc"
}
trap cleanup EXIT INT TERM

# Resolve or build pure-Rust brulion-cli-rs and precompile syncthing_live before starting daemons.
cli_bin="${BRULION_CLI_BIN:-}"
if [[ -z "$cli_bin" ]]; then
  echo "==> Building brulion-cli-rs"
  cargo build --manifest-path "$repo_root/rust/Cargo.toml" --locked -p brulion-cli --bin brulion-cli-rs
  target_dir="${CARGO_TARGET_DIR:-$repo_root/rust/target}"
  cli_bin="$target_dir/debug/brulion-cli-rs"
fi
if [[ ! -x "$cli_bin" ]]; then
  echo "syncthing-conflict-test: brulion-cli-rs binary not executable: $cli_bin" >&2
  exit 2
fi

echo "==> Compiling brulion-sync live test binary"
cargo test --manifest-path "$repo_root/rust/Cargo.toml" --locked \
  -p brulion-sync --test syncthing_live --no-run

# Allocate four distinct free loopback ports simultaneously.
read -r gui_a gui_b listen_a listen_b < <(python3 -I - <<'PY'
import socket
socks = []
ports = []
for _ in range(4):
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    ports.append(str(s.getsockname()[1]))
    socks.append(s)
for s in socks:
    s.close()
print(" ".join(ports))
PY
)
key_a="brulion-a-$RANDOM$RANDOM"
key_b="brulion-b-$RANDOM$RANDOM"

run_st_env() {
  local inst="$1"
  shift
  env \
    HOME="$work/home-$inst" \
    XDG_CONFIG_HOME="$work/home-$inst/config" \
    XDG_DATA_HOME="$work/home-$inst/data" \
    XDG_STATE_HOME="$work/home-$inst/state" \
    XDG_CACHE_HOME="$work/home-$inst/cache" \
    XDG_RUNTIME_DIR="$work/home-$inst/run" \
    "$syncthing_bin" "$@"
}

for d in a b; do
  mkdir -p "$work/home-$d/config" "$work/home-$d/data" "$work/home-$d/state" \
    "$work/home-$d/cache" "$work/home-$d/run"
  chmod 700 "$work/home-$d/run"
  run_st_env "$d" generate --home="$work/$d" --no-port-probing >/dev/null
  mkdir -p "$work/vault-$d/assets" "$work/vault-$d/Excalidraw" "$work/vault-$d/Notatki"
done

id_a="$(run_st_env a device-id --home="$work/a")"
id_b="$(run_st_env b device-id --home="$work/b")"

# Each config: its own listener, the other device at a fixed loopback address, the shared folder,
# and no default folder, discovery, relays, NAT, browser, or usage reporting.
configure() {
  python3 -I - "$@" <<'PY'
import sys, xml.etree.ElementTree as ET
config, listen, folder, me, other, other_addr = sys.argv[1:7]
tree = ET.parse(config)
root = tree.getroot()
for f in list(root.findall("folder")):
    root.remove(f)
opts = root.find("options")
for e in list(opts.findall("listenAddress")):
    opts.remove(e)
ET.SubElement(opts, "listenAddress").text = listen
for tag, value in (
    ("globalAnnounceEnabled", "false"),
    ("localAnnounceEnabled", "false"),
    ("relaysEnabled", "false"),
    ("natEnabled", "false"),
    ("urAccepted", "-1"),
    ("crashReportingEnabled", "false"),
    ("autoUpgradeIntervalH", "0"),
    ("startBrowser", "false"),
):
    e = opts.find(tag)
    if e is None:
        e = ET.SubElement(opts, tag)
    e.text = value
folder_el = ET.Element(
    "folder",
    {
        "id": "brulion",
        "label": "brulion",
        "path": folder,
        "type": "sendreceive",
        "rescanIntervalS": "3600",
        "fsWatcherEnabled": "false",
    },
)
for dev in (me, other):
    ET.SubElement(folder_el, "device", {"id": dev})
root.insert(0, folder_el)
dev_el = ET.Element(
    "device",
    {"id": other, "name": "other", "compression": "metadata", "introducer": "false"},
)
ET.SubElement(dev_el, "address").text = other_addr
root.insert(1, dev_el)
tree.write(config)
PY
}

configure "$work/a/config.xml" "tcp://127.0.0.1:$listen_a" "$work/vault-a" "$id_a" "$id_b" "tcp://127.0.0.1:$listen_b"
configure "$work/b/config.xml" "tcp://127.0.0.1:$listen_b" "$work/vault-b" "$id_b" "$id_a" "tcp://127.0.0.1:$listen_a"

echo "==> Starting two isolated Syncthing daemons ($syncthing_bin)"
start_st_daemon() {
  local inst="$1" gui="$2" key="$3"
  local runner=(env
    STNORESTART=1
    HOME="$work/home-$inst"
    XDG_CONFIG_HOME="$work/home-$inst/config"
    XDG_DATA_HOME="$work/home-$inst/data"
    XDG_STATE_HOME="$work/home-$inst/state"
    XDG_CACHE_HOME="$work/home-$inst/cache"
    XDG_RUNTIME_DIR="$work/home-$inst/run"
    "$syncthing_bin" serve --home="$work/$inst" --no-browser --no-restart
    --gui-address="http://127.0.0.1:$gui" --gui-apikey="$key"
    --log-file="$work/$inst.log"
  )
  if [[ "$has_setsid" -eq 1 ]]; then
    setsid "${runner[@]}" >/dev/null 2>&1 &
  else
    "${runner[@]}" >/dev/null 2>&1 &
  fi
  pids+=($!)
}
start_st_daemon a "$gui_a" "$key_a"
start_st_daemon b "$gui_b" "$key_b"

api() { # api a|b METHOD path
  local port key
  if [[ "$1" == a ]]; then port=$gui_a; key=$key_a; else port=$gui_b; key=$key_b; fi
  curl -sf -X "$2" -H "X-API-Key: $key" "http://127.0.0.1:$port$3"
}

wait_for() { # wait_for <what> <command...> (up to 120 s)
  local what="$1"
  shift
  for _ in $(seq 1 240); do
    if "$@" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.5
  done
  echo "syncthing-conflict-test: timed out waiting for $what" >&2
  tail -n 30 "$work/a.log" "$work/b.log" >&2 || true
  exit 1
}

connected() { api "$1" GET /rest/system/connections | grep -q '"connected": *true'; }
idle() { api "$1" GET "/rest/db/status?folder=brulion" | grep -q '"state": *"idle"'; }
in_sync() {
  idle a && idle b \
    && api a GET "/rest/db/status?folder=brulion" | grep -q '"needTotalItems": *0' \
    && api b GET "/rest/db/status?folder=brulion" | grep -q '"needTotalItems": *0'
}
scan() { api "$1" POST "/rest/db/scan?folder=brulion" >/dev/null; }

wait_for "syncthing A" api a GET /rest/system/ping
wait_for "syncthing B" api b GET /rest/system/ping
wait_for "A and B to connect" connected a

# Seed the initial drawings and Polish UTF-8 Markdown note on Device A.
svg_rel="assets/Szkic ćwiczebny.svg"
excalidraw_rel="Excalidraw/Szkic ogrodu łąka.excalidraw.md"
note_rel="Notatki/Zażółć gęślą jaźń.md"

cp "$drawings/excalidraw_freedraw.svg" "$work/vault-a/$svg_rel"
cp "$drawings/obsidian_json.excalidraw.md" "$work/vault-a/$excalidraw_rel"
cat > "$work/note-base.md" <<'MD'
# Zażółć gęślą jaźń — ąćęłńóśźż

- [ ] Kupić żółty ser i ćwikłę
- [ ] Sprawdzić łącze światłowodowe
- [ ] Odebrać książkę od Łucji
MD
cp "$work/note-base.md" "$work/vault-a/$note_rel"

echo "==> Syncing baseline drawings and Polish note A -> B"
scan a
wait_for "SVG drawing to reach B" test -f "$work/vault-b/$svg_rel"
wait_for "Excalidraw drawing to reach B" test -f "$work/vault-b/$excalidraw_rel"
wait_for "Polish note to reach B" test -f "$work/vault-b/$note_rel"
wait_for "A and B in sync (baseline)" in_sync

# Pause both devices so each mutates all three files offline.
echo "==> Pausing peers and mutating SVG, Excalidraw MD, and Polish MD on both sides"
api a POST "/rest/system/pause?device=$id_b" >/dev/null
api b POST "/rest/system/pause?device=$id_a" >/dev/null

add_line() { # add_line <excalidraw.md> <stroke-id>
  python3 -I - "$1" "$2" <<'PY'
import json, re, sys
path, new_id = sys.argv[1:3]
text = open(path, encoding="utf-8").read()
m = re.search(r"```json\n(.*?)\n```", text, re.S)
assert m is not None, f"missing json scene block in {path}"
scene = json.loads(m.group(1))
line = dict(scene["elements"][0])
line.update(
    id=new_id,
    y=line["y"] + 140 + 60 * len(scene["elements"]),
    version=1,
    versionNonce=7,
    seed=11,
)
scene["elements"].append(line)
text = text[:m.start(1)] + json.dumps(scene, indent="\t", ensure_ascii=False) + text[m.end(1):]
open(path, "w", encoding="utf-8").write(text)
PY
}

# Device A mutations.
cp "$drawings/conflict_ours.svg" "$work/vault-a/$svg_rel"
add_line "$work/vault-a/$excalidraw_rel" "kreska-z-laptopa-ąćęł"
cat > "$work/vault-a/$note_rel" <<'MD'
# Zażółć gęślą jaźń — ąćęłńóśźż

- [ ] Kupić żółty ser, ćwikłę i ogórki
- [ ] Sprawdzić łącze światłowodowe
- [ ] Odebrać książkę od Łucji
- [ ] Dodać notatkę z laptopa: ąćęłńóśźż
MD

# Ensure distinct mtimes so Syncthing deterministically produces conflict copies.
sleep 1.2

# Device B mutations.
cp "$drawings/conflict_theirs.svg" "$work/vault-b/$svg_rel"
add_line "$work/vault-b/$excalidraw_rel" "kreska-z-telefonu-ńóśźż"
cat > "$work/vault-b/$note_rel" <<'MD'
# Zażółć gęślą jaźń — ąćęłńóśźż

- [ ] Kupić żółty ser i ćwikłę
- [ ] Sprawdzić łącze światłowodowe
- [ ] Odebrać książkę od Łucji w środę
- [ ] Dopisać z telefonu: ĄĆĘŁŃÓŚŹŻ
MD

scan a
scan b
wait_for "A to finish scanning offline edits" idle a
wait_for "B to finish scanning offline edits" idle b

echo "==> Resuming peers and waiting for real *.sync-conflict-* copies on A and B"
api a POST "/rest/system/resume?device=$id_b" >/dev/null
api b POST "/rest/system/resume?device=$id_a" >/dev/null
wait_for "A and B to reconnect" connected a

copies() { [[ "$(find "$work/vault-$1" -type f -name '*.sync-conflict-*' | wc -l)" -eq 3 ]]; }
wait_for "3 conflict copies on A" copies a
wait_for "3 conflict copies on B" copies b
wait_for "A and B in sync (post-conflict)" in_sync

echo "==> Verifying brulion-sync SyncthingClient against live Syncthing A REST API"
BRULION_SYNCTHING_URL="http://127.0.0.1:$gui_a" \
  BRULION_SYNCTHING_API_KEY="$key_a" \
  BRULION_SYNCTHING_FOLDER_ID="brulion" \
  BRULION_SYNCTHING_VAULT_DIR="$work/vault-a" \
  cargo test --manifest-path "$repo_root/rust/Cargo.toml" --locked \
    -p brulion-sync --test syncthing_live syncthing_live_rest_api -- --ignored --nocapture --exact

for d in a b; do
  label="$(tr 'a-b' 'A-B' <<< "$d")"
  echo "==> Merging real Syncthing conflicts on device $label:"
  (cd "$work/vault-$d" && find . -type f -not -path './.st*' | sort | sed 's/^/    /')
  BRULION_SYNCTHING_CONFLICT_DIR="$work/vault-$d" \
    BRULION_SYNCTHING_NOTE_BASE_FILE="$work/note-base.md" \
    BRULION_CLI_BIN="$cli_bin" \
    cargo test --manifest-path "$repo_root/rust/Cargo.toml" --locked \
      -p brulion-sync --test syncthing_live syncthing_live_conflict_merge_drawings_and_notes \
      -- --ignored --nocapture --exact
done

echo "==> syncthing-conflict-test: PASS"
