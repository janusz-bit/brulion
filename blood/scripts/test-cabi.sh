#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BLOOD_DIR="$ROOT/blood"
CABI_DIR="$BLOOD_DIR/cabi"
BUILD_DIR="$CABI_DIR/build"
CONTRACTS_DIR="$ROOT/contracts"
BLOOD_DB="${BLOOD_DB:-/tmp/blood-db-cabi}"

export PATH="$HOME/.local/blood:$PATH"

if ! command -v blood >/dev/null 2>&1; then
  echo "error: blood compiler not found on PATH (expected ~/.local/blood/blood)" >&2
  exit 1
fi

CC="${CC:-clang}"
if ! command -v "$CC" >/dev/null 2>&1; then
  echo "error: C11 compiler '$CC' not found on PATH" >&2
  exit 1
fi

mkdir -p "$BUILD_DIR"

echo "==> [1/4] Building libbrulion_blood.so (cdylib, --opt=2) + brulion_blood_ffi.h..."
(
  cd "$BLOOD_DIR"
  blood --db "$BLOOD_DB" build brulion_cabi \
    --emit cdylib \
    --opt=2 \
    --emit-header "$CABI_DIR/brulion_blood_ffi.h" \
    -o "$BUILD_DIR/libbrulion_blood.so"
)

echo "==> [2/4] Building libbrulion_blood.a (staticlib, --opt=2)..."
(
  cd "$BLOOD_DIR"
  blood --db "$BLOOD_DB" build brulion_cabi \
    --emit staticlib \
    --opt=2 \
    -o "$BUILD_DIR/libbrulion_blood.a"
)

ls -lh "$BUILD_DIR/libbrulion_blood.so" "$BUILD_DIR/libbrulion_blood.a" "$CABI_DIR/brulion_blood_ffi.h"

CFLAGS=(-std=c11 -Wall -Wextra -Werror -O2 -I"$CABI_DIR" -I"$CONTRACTS_DIR")

echo "==> [3/4] Compiling & running C11 host test suite against libbrulion_blood.so (cdylib)..."
"$CC" "${CFLAGS[@]}" \
  "$CABI_DIR/compat_brulion_ffi.c" \
  "$CABI_DIR/test_cabi_host.c" \
  -L"$BUILD_DIR" -Wl,-rpath,"$BUILD_DIR" -lbrulion_blood -lpthread \
  -o "$BUILD_DIR/test_cabi_cdylib"
"$BUILD_DIR/test_cabi_cdylib"

echo "==> [4/4] Compiling & running C11 host test suite against libbrulion_blood.a (staticlib)..."
"$CC" "${CFLAGS[@]}" \
  "$CABI_DIR/compat_brulion_ffi.c" \
  "$CABI_DIR/test_cabi_host.c" \
  "$BUILD_DIR/libbrulion_blood.a" \
  -lm -lpthread -ldl \
  -o "$BUILD_DIR/test_cabi_staticlib"
"$BUILD_DIR/test_cabi_staticlib"

echo "==> PASS: Both cdylib (libbrulion_blood.so) and staticlib (libbrulion_blood.a) C11 suites passed!"
