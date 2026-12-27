#!/usr/bin/env bash
set -euo pipefail

# Builds native C11 ABI artifacts (`libbrulion_blood.so` + `libbrulion_blood.a`)
# from `blood/packages/brulion_cabi` for linking into `src-tauri` (`--features blood-engine`)
# or dynamic loading via `BRULION_BLOOD_LIB`.
#
# Usage:
#   ./blood/scripts/build-cabi.sh [--release | --dev] [--out <dir>]

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BLOOD_DIR="$ROOT/blood"
CABI_DIR="$BLOOD_DIR/cabi"
OUT_DIR="$CABI_DIR/build"
OPT_FLAGS=(--opt=2)
BLOOD_DB="${BLOOD_DB:-/tmp/blood-db-cabi}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --release)
      OPT_FLAGS=(--opt=z --lto=thin)
      shift
      ;;
    --dev)
      OPT_FLAGS=(--opt=2)
      shift
      ;;
    --out)
      OUT_DIR="$2"
      shift 2
      ;;
    -h|--help)
      echo "Usage: $0 [--release | --dev] [--out <dir>]"
      exit 0
      ;;
    *)
      echo "error: unknown option '$1'" >&2
      exit 1
      ;;
  esac
done

export PATH="$HOME/.local/blood:$PATH"
if ! command -v blood >/dev/null 2>&1; then
  echo "error: blood compiler not found on PATH (expected ~/.local/blood/blood)" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"

echo "==> Building libbrulion_blood.so (${OPT_FLAGS[*]})..."
(
  cd "$BLOOD_DIR"
  blood --db "$BLOOD_DB" build brulion_cabi \
    --emit cdylib \
    "${OPT_FLAGS[@]}" \
    -o "$OUT_DIR/libbrulion_blood.so"
)

echo "==> Building libbrulion_blood.a (${OPT_FLAGS[*]})..."
(
  cd "$BLOOD_DIR"
  blood --db "$BLOOD_DB" build brulion_cabi \
    --emit staticlib \
    "${OPT_FLAGS[@]}" \
    -o "$OUT_DIR/libbrulion_blood.a"
)

ls -lh "$OUT_DIR/libbrulion_blood.so" "$OUT_DIR/libbrulion_blood.a"
