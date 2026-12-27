#!/usr/bin/env bash
set -euo pipefail

# Builds `libbrulion_blood.{so,a}` from `blood/packages/brulion_cabi` and verifies the
# Tauri v2 (`src-tauri/`) Blood engine integration:
#   1. Default build (`cargo test --locked --lib blood_engine` + dynamic `libloading` + `clippy -D warnings`)
#   2. Direct C11 linked build (`--features blood-engine` live differential parity + multithreaded TLS + TCB tests + `clippy -D warnings`)
#   3. Contract & policy checks (`documented_events_and_commands_match_the_code`, `cargo fmt`, `cargo deny`)
#   4. Optional `--desktop`: builds `web/dist` and the real Linux Tauri v2 desktop binary
#      (`--features tauri/custom-protocol,blood-engine`) and runs live desktop E2E under Xvfb.
#
# Usage:
#   ./blood/scripts/test-tauri-blood.sh [--release] [--desktop]

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BUILD_MODE="--dev"
RUN_DESKTOP=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --release) BUILD_MODE="--release"; shift ;;
    --desktop) RUN_DESKTOP=1; shift ;;
    -h|--help)
      echo "Usage: $0 [--release] [--desktop]"
      exit 0
      ;;
    *)
      echo "error: unknown option '$1'" >&2
      exit 1
      ;;
  esac
done

echo "==> [1/4] Building libbrulion_blood.{so,a} ($BUILD_MODE)..."
"$ROOT/blood/scripts/build-cabi.sh" "$BUILD_MODE"

echo "==> [2/4] Verifying src-tauri default build (dynamic libloading + clippy)..."
(
  cd "$ROOT/src-tauri"
  cargo fmt --all --check
  cargo test --locked --lib blood_engine -- --nocapture
  cargo test --locked --lib documented_events_and_commands_match_the_code
  cargo clippy --locked --all-targets -- -D warnings
)

echo "==> [3/4] Verifying src-tauri --features blood-engine (live linked C11 parity + clippy)..."
(
  cd "$ROOT/src-tauri"
  cargo test --locked --features blood-engine --lib blood_engine -- --nocapture
  cargo test --locked --features blood-engine --lib documented_events_and_commands_match_the_code
  cargo clippy --locked --features blood-engine --all-targets -- -D warnings
  if command -v cargo-deny >/dev/null 2>&1; then
    cargo deny --config ../rust/deny.toml --workspace --locked check advisories licenses bans sources
  else
    echo "note: cargo-deny not installed on PATH; skipping local cargo deny check (enforced by CI)"
  fi
)

if [[ "$RUN_DESKTOP" -eq 1 ]]; then
  echo "==> [4/4] Building web/dist & real Tauri v2 desktop binary with --features blood-engine..."
  if [[ ! -d "$ROOT/web/node_modules" ]]; then
    npm --prefix "$ROOT/web" ci
  fi
  npm --prefix "$ROOT/web" run build
  (
    cd "$ROOT/src-tauri"
    cargo build --locked --bin brulion --features tauri/custom-protocol,blood-engine
  )
  echo "==> Running real desktop E2E smoke test against Blood-backed Tauri v2 binary..."
  "$ROOT/scripts/desktop-test.sh" --app "$ROOT/src-tauri/target/debug/brulion" -- --test-name-pattern "starts|state|journal|bootstrap"
else
  echo "==> [4/4] Skipped real desktop binary E2E (pass --desktop to run full Xvfb Tauri test)."
fi

echo "==> PASS: Tauri v2 + Blood C11 engine verification complete!"
