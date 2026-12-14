#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Real CalDAV integration test against Radicale (via PATH or `nix build nixpkgs#radicale`) and
# pure-Rust `brulion-caldav` + `brulion-cli-rs`.
#
# Starts an ephemeral Radicale on a free loopback port of 127.0.0.1 with isolated HOME/XDG dirs
# and temporary storage, seeds a task calendar ("Zadania", VTODO) and an event calendar
# ("Spotkania", VEVENT, recurring Europe/Warsaw Stand-up), and runs
# `brulion-caldav`'s `radicale_live` suite (bidirectional tasks + two-device events via
# `brulion-cli-rs` inbox intents, including Polish UTF-8 diacritics ąćęłńóśźż).
#
# Usage:
#   scripts/caldav-radicale-test.sh [extra cargo test args...]
#   BRULION_CLI_BIN=/path/to/brulion-cli-rs scripts/caldav-radicale-test.sh
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

for tool in curl python3 cargo; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "caldav-radicale-test: missing required tool '$tool' (run inside 'nix develop' or install via scripts/rust-setup.sh)" >&2
    exit 2
  fi
done

resolve_radicale() {
  if command -v radicale >/dev/null 2>&1; then
    command -v radicale
    return 0
  fi
  if command -v nix >/dev/null 2>&1; then
    local out
    out="$(nix build --no-link --print-out-paths --inputs-from "$repo_root" nixpkgs#radicale 2>/dev/null \
      || nix build --no-link --print-out-paths nixpkgs#radicale)"
    if [[ -x "$out/bin/radicale" ]]; then
      printf '%s\n' "$out/bin/radicale"
      return 0
    fi
  fi
  echo "caldav-radicale-test: 'radicale' not found on PATH and could not be fetched via nix" >&2
  exit 2
}

radicale_bin="$(resolve_radicale)"

work="$(mktemp -d "${TMPDIR:-/tmp}/brulion-radicale-XXXXXX")"
radicale_pid=""
has_setsid=0
if command -v setsid >/dev/null 2>&1; then
  has_setsid=1
fi
cleanup() {
  local rc=$?
  if [[ -n "$radicale_pid" ]]; then
    if [[ "$has_setsid" -eq 1 ]]; then
      kill -TERM -- "-$radicale_pid" 2>/dev/null || true
    fi
    kill -TERM "$radicale_pid" 2>/dev/null || true
    for _ in $(seq 1 30); do
      if [[ "$has_setsid" -eq 1 ]]; then
        kill -0 -- "-$radicale_pid" 2>/dev/null || break
      else
        kill -0 "$radicale_pid" 2>/dev/null || break
      fi
      sleep 0.1
    done
    if [[ "$has_setsid" -eq 1 ]]; then
      kill -KILL -- "-$radicale_pid" 2>/dev/null || true
    fi
    kill -KILL "$radicale_pid" 2>/dev/null || true
    wait "$radicale_pid" 2>/dev/null || true
  fi
  rm -rf "$work"
  exit "$rc"
}
trap cleanup EXIT INT TERM

# Resolve or build pure-Rust brulion-cli-rs before launching Radicale.
cli_bin="${BRULION_CLI_BIN:-}"
if [[ -z "$cli_bin" ]]; then
  echo "==> Building brulion-cli-rs"
  cargo build --manifest-path "$repo_root/rust/Cargo.toml" --locked -p brulion-cli --bin brulion-cli-rs
  target_dir="${CARGO_TARGET_DIR:-$repo_root/rust/target}"
  cli_bin="$target_dir/debug/brulion-cli-rs"
fi
if [[ ! -x "$cli_bin" ]]; then
  echo "caldav-radicale-test: brulion-cli-rs binary not executable: $cli_bin" >&2
  exit 2
fi

port="$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')"
user="jan"
password='hasło-żółw 1'

mkdir -p "$work/collections" "$work/radicale-home/config" "$work/radicale-home/data" \
  "$work/radicale-home/state" "$work/radicale-home/cache" "$work/radicale-home/run"
chmod 700 "$work/radicale-home/run"

printf '%s:%s\n' "$user" "$password" > "$work/users"
cat > "$work/config" <<CONF
[server]
hosts = 127.0.0.1:$port

[auth]
type = htpasswd
htpasswd_filename = $work/users
htpasswd_encryption = plain

[storage]
filesystem_folder = $work/collections

[logging]
level = info
CONF

echo "==> Starting ephemeral Radicale on 127.0.0.1:$port ($radicale_bin)"
radicale_cmd=(env
  HOME="$work/radicale-home"
  XDG_CONFIG_HOME="$work/radicale-home/config"
  XDG_DATA_HOME="$work/radicale-home/data"
  XDG_STATE_HOME="$work/radicale-home/state"
  XDG_CACHE_HOME="$work/radicale-home/cache"
  XDG_RUNTIME_DIR="$work/radicale-home/run"
  "$radicale_bin" --config "$work/config"
)
if [[ "$has_setsid" -eq 1 ]]; then
  setsid "${radicale_cmd[@]}" > "$work/radicale.log" 2>&1 &
else
  "${radicale_cmd[@]}" > "$work/radicale.log" 2>&1 &
fi
radicale_pid=$!

url="http://127.0.0.1:$port/"
ready=0
for _ in $(seq 1 100); do
  if ! kill -0 "$radicale_pid" 2>/dev/null; then
    echo "caldav-radicale-test: Radicale exited unexpectedly:" >&2
    cat "$work/radicale.log" >&2 || true
    exit 1
  fi
  if curl -s -o /dev/null -u "$user:$password" -X PROPFIND -H 'Depth: 0' "$url"; then
    ready=1
    break
  fi
  sleep 0.2
done
if [[ "$ready" -ne 1 ]]; then
  echo "caldav-radicale-test: timed out waiting for Radicale on $url" >&2
  tail -n 40 "$work/radicale.log" >&2 || true
  exit 1
fi

echo "==> Seeding CalDAV collections (Zadania VTODO + Spotkania VEVENT)"
curl -sf -u "$user:$password" -X MKCALENDAR "${url}${user}/zadania/" \
  -H 'Content-Type: application/xml' \
  --data '<?xml version="1.0"?><C:mkcalendar xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:set><D:prop><D:displayname>Zadania</D:displayname><C:supported-calendar-component-set><C:comp name="VTODO"/></C:supported-calendar-component-set></D:prop></D:set></C:mkcalendar>' >/dev/null

printf 'BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\nBEGIN:VTODO\r\nUID:ser\r\nDTSTAMP:20261101T000000Z\r\nSUMMARY:Kupić żółty ser\r\nDUE;VALUE=DATE:20261121\r\nEND:VTODO\r\nEND:VCALENDAR\r\n' \
  | curl -sf -u "$user:$password" -X PUT "${url}${user}/zadania/ser.ics" \
      -H 'Content-Type: text/calendar; charset=utf-8' --data-binary @- >/dev/null

curl -sf -u "$user:$password" -X MKCALENDAR "${url}${user}/spotkania/" \
  -H 'Content-Type: application/xml' \
  --data '<?xml version="1.0"?><C:mkcalendar xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:set><D:prop><D:displayname>Spotkania</D:displayname><C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set></D:prop></D:set></C:mkcalendar>' >/dev/null

printf 'BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\nBEGIN:VEVENT\r\nUID:stand\r\nDTSTAMP:20261101T000000Z\r\nDTSTART;TZID=Europe/Warsaw:20261201T093000\r\nDTEND;TZID=Europe/Warsaw:20261201T094500\r\nRRULE:FREQ=DAILY;COUNT=10\r\nSUMMARY:Stand-up\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n' \
  | curl -sf -u "$user:$password" -X PUT "${url}${user}/spotkania/stand.ics" \
      -H 'Content-Type: text/calendar; charset=utf-8' --data-binary @- >/dev/null

echo "==> Running brulion-caldav live Radicale + brulion-cli integration tests"
if ! BRULION_RADICALE_URL="$url" \
  BRULION_RADICALE_USER="$user" \
  BRULION_RADICALE_PASSWORD="$password" \
  BRULION_CLI_BIN="$cli_bin" \
  TZ="Europe/Warsaw" \
  cargo test --manifest-path "$repo_root/rust/Cargo.toml" --locked \
    -p brulion-caldav --test radicale_live -- --ignored --nocapture --test-threads=1 "$@"; then
  echo "caldav-radicale-test: tests failed; Radicale log tail:" >&2
  tail -n 40 "$work/radicale.log" >&2 || true
  exit 1
fi

echo "==> caldav-radicale-test: PASS"
