#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# (The checks run through wait_for, which shellcheck cannot follow.)
# shellcheck disable=SC2329
#
# Real two-instance Syncthing conflict-merge integration test (via PATH or
# `nix build nixpkgs#syncthing`) with pure-Rust `brulion-sync` + `brulion-drawing` +
# `brulion-canvas` + `brulion-cli-rs`, and `brulion-app-io`'s `ConflictResolver` over a real vault
# and its History.
#
# Starts two isolated Syncthing daemons over 127.0.0.1 (no discovery, no relays, no NAT, isolated
# HOME/XDG dirs), syncs a Brulion SVG drawing, an Obsidian `.excalidraw.md` drawing, a Polish
# UTF-8 Markdown note (`ąćęłńóśźż` / `ĄĆĘŁŃÓŚŹŻ`) and a JSON Canvas with Polish cards, pauses both
# peers, edits all four files on both sides — through the real vault, so each device's on-disk
# History (in its own state folder, never synced) records the version both started from — and
# resumes until real `*.sync-conflict-*` copies appear on both devices. Then, on both devices A
# and B, it verifies `SyncthingClient` against the live REST API, merges the drawing, canvas and
# note conflicts with `brulion-sync` + `brulion-drawing` + `brulion-canvas` + `brulion-cli-rs`, and
# resolves all four with `ConflictResolver`: it has to pick the common version out of History by
# itself, merge the drawings, the canvas and the note keeping both devices' edits, and move the
# copies to `.trash/`.
#
# It also syncs a note encrypted with a Polish password (`Sejf/Pamiętnik.mdenc`, Meld Encrypt's
# format), edited on both devices while they are apart — each through the real app shell
# (`brulion-app-shell`'s `encryption.unlockNote` + `page.write`, its device state in an app data
# folder of its own) — and checks that both versions survive (the note and its
# `*.sync-conflict-*.mdenc` copy, each decrypting to one device's text with the password), that the
# app lists the copy as a conflict it never merges as text, and that no line of the note's text nor
# its password is anywhere on either device's disk in the clear: the Syncthing folders, the apps'
# device state and History, the Syncthing homes.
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

echo "==> Compiling the brulion-sync and brulion-app-io live test binaries"
cargo test --manifest-path "$repo_root/rust/Cargo.toml" --locked \
  -p brulion-sync --test syncthing_live --no-run
cargo test --manifest-path "$repo_root/rust/Cargo.toml" --locked \
  -p brulion-app-io --test conflicts --no-run
cargo test --manifest-path "$repo_root/rust/Cargo.toml" --locked \
  -p brulion-app-shell --test syncthing_encrypted_live --no-run

# run_live_test <crate> <test binary> <exact test name> [VAR=value…]: runs that one `#[ignore]`
# test with the given environment. A name that matches no test would pass with "0 passed", so the
# run counts only when exactly one test passed.
run_live_test() {
  local crate="$1" binary="$2" name="$3" log="$work/live-test.log"
  shift 3
  env "$@" cargo test --manifest-path "$repo_root/rust/Cargo.toml" --locked \
    -p "$crate" --test "$binary" "$name" -- --ignored --nocapture --exact 2>&1 | tee "$log"
  if ! grep -q "^test result: ok\. 1 passed; 0 failed" "$log"; then
    echo "syncthing-conflict-test: $crate's $name did not run" >&2
    exit 1
  fi
}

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
  mkdir -p "$work/vault-$d/assets" "$work/vault-$d/Excalidraw" "$work/vault-$d/Notatki" \
    "$work/vault-$d/Tablice"
  # What each device edits offline, and the device's own state folder (History): outside the
  # folder Syncthing shares.
  mkdir -p "$work/edits-$d/assets" "$work/edits-$d/Excalidraw" "$work/edits-$d/Notatki" \
    "$work/edits-$d/Tablice" "$work/state-$d"
  # The app's data folder of the device (its device state: History, index, caches).
  mkdir -p "$work/app-$d"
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

# Seed the initial drawings, Polish UTF-8 Markdown note and JSON Canvas on Device A.
svg_rel="assets/Szkic ćwiczebny.svg"
excalidraw_rel="Excalidraw/Szkic ogrodu łąka.excalidraw.md"
note_rel="Notatki/Zażółć gęślą jaźń.md"
canvas_rel="Tablice/Plan ogródka żółć.canvas"

cp "$drawings/excalidraw_freedraw.svg" "$work/vault-a/$svg_rel"
cp "$drawings/obsidian_json.excalidraw.md" "$work/vault-a/$excalidraw_rel"
cat > "$work/note-base.md" <<'MD'
# Zażółć gęślą jaźń — ąćęłńóśźż

- [ ] Kupić żółty ser i ćwikłę
- [ ] Sprawdzić łącze światłowodowe
- [ ] Odebrać książkę od Łucji
MD
cp "$work/note-base.md" "$work/vault-a/$note_rel"
# A canvas as Obsidian writes one: tab indentation, one card or connection per line.
cat > "$work/canvas-base.canvas" <<'JSON'
{
	"nodes":[
		{"id":"grzadka","type":"text","text":"Grządka warzywna: ąćęłńóśźż","x":0,"y":0,"width":260,"height":80},
		{"id":"sciezka","type":"text","text":"Ścieżka żwirowa","x":320,"y":0,"width":260,"height":80},
		{"id":"kompost","type":"text","text":"Kompostownik (do usunięcia)","x":0,"y":160,"width":260,"height":80},
		{"id":"studnia","type":"text","text":"Studnia głębinowa","x":320,"y":160,"width":260,"height":80},
		{"id":"altana","type":"text","text":"Altana pod jabłonią","x":640,"y":0,"width":260,"height":80}
	],
	"edges":[
		{"id":"grzadka-sciezka","fromNode":"grzadka","fromSide":"right","toNode":"sciezka","toSide":"left"},
		{"id":"sciezka-altana","fromNode":"sciezka","fromSide":"right","toNode":"altana","toSide":"left","label":"Dojście: żółć"}
	]
}
JSON
cp "$work/canvas-base.canvas" "$work/vault-a/$canvas_rel"

# The encrypted note: its texts live only in this script's variables and the tests' environment,
# never in a file.
enc_rel="Sejf/Pamiętnik.mdenc"
enc_password="Źdźbło trawy — ąćęłńóśźż"
enc_base="# Zażółć gęślą jaźń — sejf

- Kod do furtki: 4711-ąćęłńóśźż
- Hasło do Wi-Fi: Gżegżółka-2026
"
enc_text_a="# Zażółć gęślą jaźń — sejf

- Kod do furtki: 4711-ąćęłńóśźż (zmieniony na laptopie)
- Hasło do Wi-Fi: Gżegżółka-2026
- Notatka z laptopa: źrebię w zbożu 0815
"
enc_text_b="# Zażółć gęślą jaźń — sejf

- Kod do furtki: 4711-ąćęłńóśźż
- Hasło do Wi-Fi: Gżegżółka-2026, zmienić w środę
- Dopisek z telefonu: ĄĆĘŁŃÓŚŹŻ 9090
"
edit_encrypted() { # edit_encrypted a|b <text>: as that device's app
  run_live_test brulion-app-shell syncthing_encrypted_live encrypted_note_edit_on_device \
    BRULION_SYNCTHING_VAULT_DIR="$work/vault-$1" \
    BRULION_SYNCTHING_APP_DATA_DIR="$work/app-$1" \
    BRULION_SYNCTHING_ENC_PAGE="$enc_rel" \
    BRULION_SYNCTHING_ENC_PASSWORD="$enc_password" \
    BRULION_SYNCTHING_ENC_TEXT="$2"
}
echo "==> Encrypting a Polish note on A with the app"
edit_encrypted a "$enc_base"

echo "==> Syncing baseline drawings, Polish note and canvas A -> B"
scan a
wait_for "SVG drawing to reach B" test -f "$work/vault-b/$svg_rel"
wait_for "Excalidraw drawing to reach B" test -f "$work/vault-b/$excalidraw_rel"
wait_for "Polish note to reach B" test -f "$work/vault-b/$note_rel"
wait_for "canvas to reach B" test -f "$work/vault-b/$canvas_rel"
wait_for "encrypted note to reach B" test -f "$work/vault-b/$enc_rel"
wait_for "A and B in sync (baseline)" in_sync

# Pause both devices so each edits all four files offline.
echo "==> Pausing peers and editing SVG, Excalidraw MD, Polish MD, and canvas on both sides"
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

# A device's edits are staged in edits-<d>/ and then made in its Syncthing folder as the app makes
# them — written through the real vault, whose on-disk History (state-<d>/history) keeps the
# version each write replaces. That version, the one both devices had, is what `ConflictResolver`
# later has to find by itself as the base of its merges.
apply_offline_edits() { # apply_offline_edits a|b
  run_live_test brulion-app-io conflicts syncthing_live::offline_edits_record_history \
    BRULION_SYNCTHING_VAULT_DIR="$work/vault-$1" \
    BRULION_SYNCTHING_STATE_DIR="$work/state-$1" \
    BRULION_SYNCTHING_EDITS_DIR="$work/edits-$1"
}

# Device A (the laptop): another drawing, a new line, two note lines, and on the canvas a card's
# text changed, a card deleted, a card and a connection added.
cp "$drawings/conflict_ours.svg" "$work/edits-a/$svg_rel"
cp "$work/vault-a/$excalidraw_rel" "$work/edits-a/$excalidraw_rel"
add_line "$work/edits-a/$excalidraw_rel" "kreska-z-laptopa-ąćęł"
cat > "$work/edits-a/$note_rel" <<'MD'
# Zażółć gęślą jaźń — ąćęłńóśźż

- [ ] Kupić żółty ser, ćwikłę i ogórki
- [ ] Sprawdzić łącze światłowodowe
- [ ] Odebrać książkę od Łucji
- [ ] Dodać notatkę z laptopa: ąćęłńóśźż
MD
cat > "$work/edits-a/$canvas_rel" <<'JSON'
{
	"nodes":[
		{"id":"szklarnia-laptop-ąćęł","type":"text","text":"Szklarnia z laptopa: ąćęłńóśźż","x":0,"y":320,"width":260,"height":80},
		{"id":"grzadka","type":"text","text":"Grządka warzywna: ąćęłńóśźż + pomidory (laptop)","x":0,"y":0,"width":260,"height":80},
		{"id":"sciezka","type":"text","text":"Ścieżka żwirowa","x":320,"y":0,"width":260,"height":80},
		{"id":"studnia","type":"text","text":"Studnia głębinowa","x":320,"y":160,"width":260,"height":80},
		{"id":"altana","type":"text","text":"Altana pod jabłonią","x":640,"y":0,"width":260,"height":80}
	],
	"edges":[
		{"id":"grzadka-szklarnia","fromNode":"grzadka","fromSide":"bottom","toNode":"szklarnia-laptop-ąćęł","toSide":"top"},
		{"id":"grzadka-sciezka","fromNode":"grzadka","fromSide":"right","toNode":"sciezka","toSide":"left"},
		{"id":"sciezka-altana","fromNode":"sciezka","fromSide":"right","toNode":"altana","toSide":"left","label":"Dojście: żółć"}
	]
}
JSON
apply_offline_edits a
edit_encrypted a "$enc_text_a"

# Ensure distinct mtimes so Syncthing deterministically produces conflict copies.
sleep 1.2

# Device B (the phone): another drawing, a new line, two note lines, and on the canvas the same
# card moved, another card's text changed, a card and a connection added.
cp "$drawings/conflict_theirs.svg" "$work/edits-b/$svg_rel"
cp "$work/vault-b/$excalidraw_rel" "$work/edits-b/$excalidraw_rel"
add_line "$work/edits-b/$excalidraw_rel" "kreska-z-telefonu-ńóśźż"
cat > "$work/edits-b/$note_rel" <<'MD'
# Zażółć gęślą jaźń — ąćęłńóśźż

- [ ] Kupić żółty ser i ćwikłę
- [ ] Sprawdzić łącze światłowodowe
- [ ] Odebrać książkę od Łucji w środę
- [ ] Dopisać z telefonu: ĄĆĘŁŃÓŚŹŻ
MD
cat > "$work/edits-b/$canvas_rel" <<'JSON'
{
	"nodes":[
		{"id":"oczko-telefon-ńóśźż","type":"text","text":"Oczko wodne z telefonu: ĄĆĘŁŃÓŚŹŻ","x":640,"y":160,"width":260,"height":80},
		{"id":"grzadka","type":"text","text":"Grządka warzywna: ąćęłńóśźż","x":-40,"y":-120,"width":260,"height":80},
		{"id":"sciezka","type":"text","text":"Ścieżka żwirowa (poszerzyć w środę)","x":320,"y":0,"width":260,"height":80},
		{"id":"kompost","type":"text","text":"Kompostownik (do usunięcia)","x":0,"y":160,"width":260,"height":80},
		{"id":"studnia","type":"text","text":"Studnia głębinowa","x":320,"y":160,"width":260,"height":80},
		{"id":"altana","type":"text","text":"Altana pod jabłonią","x":640,"y":0,"width":260,"height":80}
	],
	"edges":[
		{"id":"altana-oczko","fromNode":"altana","fromSide":"bottom","toNode":"oczko-telefon-ńóśźż","toSide":"top"},
		{"id":"grzadka-sciezka","fromNode":"grzadka","fromSide":"right","toNode":"sciezka","toSide":"left"},
		{"id":"sciezka-altana","fromNode":"sciezka","fromSide":"right","toNode":"altana","toSide":"left","label":"Dojście: żółć"}
	]
}
JSON
apply_offline_edits b
edit_encrypted b "$enc_text_b"

scan a
scan b
wait_for "A to finish scanning offline edits" idle a
wait_for "B to finish scanning offline edits" idle b

echo "==> Resuming peers and waiting for real *.sync-conflict-* copies on A and B"
api a POST "/rest/system/resume?device=$id_b" >/dev/null
api b POST "/rest/system/resume?device=$id_a" >/dev/null
wait_for "A and B to reconnect" connected a

copies() { [[ "$(find "$work/vault-$1" -type f -name '*.sync-conflict-*' | wc -l)" -eq 5 ]]; }
wait_for "5 conflict copies on A" copies a
wait_for "5 conflict copies on B" copies b
wait_for "A and B in sync (post-conflict)" in_sync

echo "==> Verifying brulion-sync SyncthingClient against live Syncthing A REST API"
run_live_test brulion-sync syncthing_live syncthing_live_rest_api \
  BRULION_SYNCTHING_URL="http://127.0.0.1:$gui_a" \
  BRULION_SYNCTHING_API_KEY="$key_a" \
  BRULION_SYNCTHING_FOLDER_ID="brulion" \
  BRULION_SYNCTHING_VAULT_DIR="$work/vault-a"

for d in a b; do
  label="$(tr 'a-b' 'A-B' <<< "$d")"
  echo "==> Opening both versions of the encrypted note on device $label"
  run_live_test brulion-app-shell syncthing_encrypted_live encrypted_conflict_keeps_both_versions \
    BRULION_SYNCTHING_VAULT_DIR="$work/vault-$d" \
    BRULION_SYNCTHING_APP_DATA_DIR="$work/app-$d" \
    BRULION_SYNCTHING_ENC_PAGE="$enc_rel" \
    BRULION_SYNCTHING_ENC_PASSWORD="$enc_password" \
    BRULION_SYNCTHING_ENC_TEXT_A="$enc_text_a" \
    BRULION_SYNCTHING_ENC_TEXT_B="$enc_text_b"
done

for d in a b; do
  label="$(tr 'a-b' 'A-B' <<< "$d")"
  echo "==> Merging real Syncthing conflicts on device $label:"
  (cd "$work/vault-$d" && find . -type f -not -path './.st*' | sort | sed 's/^/    /')
  run_live_test brulion-sync syncthing_live syncthing_live_conflict_merge_drawings_and_notes \
    BRULION_SYNCTHING_CONFLICT_DIR="$work/vault-$d" \
    BRULION_SYNCTHING_NOTE_BASE_FILE="$work/note-base.md" \
    BRULION_SYNCTHING_CANVAS_BASE_FILE="$work/canvas-base.canvas" \
    BRULION_CLI_BIN="$cli_bin"

  echo "==> Resolving all four conflicts on device $label with ConflictResolver and its History"
  run_live_test brulion-app-io conflicts \
    syncthing_live::conflict_resolver_merges_with_history_base \
    BRULION_SYNCTHING_CONFLICT_DIR="$work/vault-$d" \
    BRULION_SYNCTHING_STATE_DIR="$work/state-$d" \
    BRULION_SYNCTHING_NOTE_BASE_FILE="$work/note-base.md" \
    BRULION_SYNCTHING_CANVAS_BASE_FILE="$work/canvas-base.canvas"
done

echo "==> Looking for the encrypted note's text in the clear on both devices"
# Every line of every version of the note, and its password, in any file of either device: the
# Syncthing folders (with .trash/ and .stversions), the apps' device state, the vault History of
# the merges above, the Syncthing homes and their databases.
leaks=0
while IFS= read -r secret; do
  [[ "${#secret}" -ge 8 ]] || continue
  for dir in "$work"/vault-a "$work"/vault-b "$work"/app-a "$work"/app-b \
    "$work"/state-a "$work"/state-b "$work"/a "$work"/b "$work"/home-a "$work"/home-b; do
    while IFS= read -r file; do
      echo "syncthing-conflict-test: plaintext of the encrypted note in ${file#"$work"/}" >&2
      leaks=$((leaks + 1))
    done < <(grep -rlaF -e "$secret" -- "$dir" || true)
  done
done < <(printf '%s\n%s\n%s\n%s\n' "$enc_base" "$enc_text_a" "$enc_text_b" "$enc_password" \
  | sed 's/^[-#] //' | sort -u)
if [[ "$leaks" -ne 0 ]]; then
  echo "syncthing-conflict-test: $leaks file(s) hold the encrypted note's text in the clear" >&2
  exit 1
fi
checked="$(find "$work"/vault-a "$work"/vault-b "$work"/app-a "$work"/app-b -type f | wc -l)"
echo "    no plaintext in $checked files of the folders and the apps' state (and the Syncthing homes)"

echo "==> syncthing-conflict-test: PASS"
