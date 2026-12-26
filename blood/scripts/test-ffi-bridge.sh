#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BRIDGE_DIR="$ROOT/blood/ffi-bridge"
RUST_DIR="$ROOT/rust"

export PATH="$HOME/.local/blood:$PATH"

if ! command -v blood >/dev/null 2>&1; then
  echo "error: blood compiler not found on PATH (expected ~/.local/blood/blood)" >&2
  exit 1
fi

echo "==> Building audited Rust brulion-platform-ffi (release)..."
(cd "$RUST_DIR" && cargo build --release -p brulion-platform-ffi)

mkdir -p "$BRIDGE_DIR/lib"
cp "$RUST_DIR/target/release/libbrulion_platform_ffi.so" "$BRIDGE_DIR/lib/"

echo "==> Running Blood C11 FFI bridge check and live audited-crypto tests..."
(
  cd "$BRIDGE_DIR"
  LD_LIBRARY_PATH="$BRIDGE_DIR/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" blood check
  LD_LIBRARY_PATH="$BRIDGE_DIR/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" blood lint
  LD_LIBRARY_PATH="$BRIDGE_DIR/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" blood test --show-output
)
