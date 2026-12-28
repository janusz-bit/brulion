#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
BRIDGE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
BLOOD_DIR="$(cd "$BRIDGE_DIR/.." && pwd)"
ROOT="$(cd "$BLOOD_DIR/.." && pwd)"

export PATH="$HOME/.local/blood:$PATH"

if ! command -v blood >/dev/null 2>&1; then
  echo "error: blood compiler not found on PATH (expected ~/.local/blood/blood)" >&2
  exit 1
fi
if ! command -v clang >/dev/null 2>&1; then
  echo "error: clang not found on PATH" >&2
  exit 1
fi

RUST_TARGET_DIR="${BRULION_N3_RUST_TARGET:-/tmp/brulion-n3-rust-target}"
BLOOD_OUT_DIR="${BRULION_N3_BLOOD_OUT:-/tmp/brulion-n3-host-blood}"
BUILD_DIR="${BRULION_N3_ADAPTER_BUILD:-/tmp/brulion-n3-hybrid-adapter}"
BLOOD_DB="${BLOOD_DB:-/tmp/blood-db-host-adapters}"

mkdir -p "$BLOOD_OUT_DIR" "$BUILD_DIR"

RUST_SO="$RUST_TARGET_DIR/release/libbrulion_platform_ffi.so"
if [[ ! -f "$RUST_SO" ]] || ! nm -D "$RUST_SO" 2>/dev/null | grep -E ' T brulion_session_host_effect$' >/dev/null; then
  echo "==> Building audited Rust libbrulion_platform_ffi.so into $RUST_TARGET_DIR..."
  cargo build --release \
    --manifest-path "$ROOT/rust/Cargo.toml" \
    -p brulion-platform-ffi \
    --target-dir "$RUST_TARGET_DIR"
else
  echo "==> Reusing existing audited Rust $RUST_SO"
fi

BLOOD_SO="$BLOOD_OUT_DIR/libbrulion_blood.so"
if [[ ! -f "$BLOOD_SO" ]]; then
  echo "==> Building pure-Blood libbrulion_blood.so into $BLOOD_OUT_DIR..."
  (
    cd "$BLOOD_DIR"
    blood --db "$BLOOD_DB" build brulion_cabi \
      --emit cdylib --opt=2 \
      -o "$BLOOD_SO"
  )
else
  echo "==> Reusing existing pure-Blood $BLOOD_SO"
fi

echo "==> Compiling C11 hybrid adapter shared library (-std=c11 -Wall -Wextra -Werror -Wpedantic)..."
clang -std=c11 -Wall -Wextra -Werror -Wpedantic -fPIC -shared \
  -I"$BRIDGE_DIR/c_adapter" \
  -I"$BLOOD_DIR/cabi" \
  -I"$ROOT/contracts" \
  "$BRIDGE_DIR/c_adapter/brulion_hybrid_host.c" \
  -L"$BLOOD_OUT_DIR" -L"$RUST_TARGET_DIR/release" \
  -Wl,-rpath,"$BLOOD_OUT_DIR" -Wl,-rpath,"$RUST_TARGET_DIR/release" \
  -lbrulion_blood -lbrulion_platform_ffi -lm -lpthread \
  -o "$BUILD_DIR/libbrulion_hybrid_host.so"

echo "==> Compiling & running live dual-backend test_hybrid_host..."
clang -std=c11 -Wall -Wextra -Werror -Wpedantic \
  -I"$BRIDGE_DIR/c_adapter" \
  -I"$BLOOD_DIR/cabi" \
  -I"$ROOT/contracts" \
  "$BRIDGE_DIR/c_adapter/test_hybrid_host.c" \
  -L"$BUILD_DIR" -L"$BLOOD_OUT_DIR" -L"$RUST_TARGET_DIR/release" \
  -Wl,-rpath,"$BUILD_DIR" -Wl,-rpath,"$BLOOD_OUT_DIR" -Wl,-rpath,"$RUST_TARGET_DIR/release" \
  -lbrulion_hybrid_host -lbrulion_blood -lbrulion_platform_ffi -lm -lpthread \
  -o "$BUILD_DIR/test_hybrid_host"

BRULION_KEYCHAIN_BACKEND=memory \
  LD_LIBRARY_PATH="$BUILD_DIR:$BLOOD_OUT_DIR:$RUST_TARGET_DIR/release${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  "$BUILD_DIR/test_hybrid_host"
