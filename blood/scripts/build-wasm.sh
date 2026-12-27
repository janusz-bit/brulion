#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BLOOD_DIR="$ROOT/blood"
OUT_DIR="$BLOOD_DIR/wasm/build"
OUT_WASM="$OUT_DIR/brulion-blood.wasm"
E2E_SCRIPT="$BLOOD_DIR/wasm/test-wasm-e2e.mjs"
DB_DIR="${BLOOD_WASM_DB:-/tmp/blood-db-wasm}"

export PATH="$HOME/.local/blood:$PATH"

if ! command -v blood >/dev/null 2>&1; then
  echo "error: blood compiler not found on PATH (expected ~/.local/blood/blood)" >&2
  exit 1
fi

locate_wasm_ld() {
  if [[ -n "${BLOOD_WASM_LD:-}" && -x "${BLOOD_WASM_LD}" ]]; then
    printf '%s\n' "$BLOOD_WASM_LD"
    return 0
  fi
  if command -v wasm-ld >/dev/null 2>&1; then
    command -v wasm-ld
    return 0
  fi
  local candidate
  for candidate in /opt/rustup/toolchains/*/lib/rustlib/x86_64-unknown-linux-gnu/bin/gcc-ld/wasm-ld; do
    if [[ -x "$candidate" ]]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

if ! WASM_LD_PATH="$(locate_wasm_ld)"; then
  echo "error: wasm-ld not found (set BLOOD_WASM_LD, add wasm-ld to PATH, or install rustup toolchain)" >&2
  exit 1
fi

export BLOOD_WASM_LD="$WASM_LD_PATH"
mkdir -p "$OUT_DIR"

echo "==> Using blood: $(command -v blood) ($(blood --version))"
echo "==> Using wasm-ld: $BLOOD_WASM_LD"
echo "==> Building freestanding wasm32-unknown cdylib (--opt=z --lto=full)..."

(
  cd "$BLOOD_DIR"
  blood --db "$DB_DIR" build brulion_wasm \
    --target wasm32-unknown \
    --emit cdylib \
    --opt=z \
    --lto=full \
    -o "$OUT_WASM"
)

if [[ ! -f "$OUT_WASM" ]]; then
  echo "error: expected output artifact not produced: $OUT_WASM" >&2
  exit 1
fi

RAW_BYTES="$(wc -c < "$OUT_WASM" | tr -d ' ')"
GZIP_BYTES="$(gzip -9 -c "$OUT_WASM" | wc -c | tr -d ' ')"
RAW_KB="$(awk "BEGIN { printf \"%.1f\", $RAW_BYTES / 1024 }")"
GZIP_KB="$(awk "BEGIN { printf \"%.1f\", $GZIP_BYTES / 1024 }")"

echo "==> Artifact: $OUT_WASM"
echo "==> Size (raw):    ${RAW_BYTES} bytes (${RAW_KB} KiB)"
echo "==> Size (gzip-9): ${GZIP_BYTES} bytes (${GZIP_KB} KiB)"

if [[ "${1:-}" == "--build-only" ]]; then
  exit 0
fi

if ! command -v node >/dev/null 2>&1; then
  echo "error: node not found on PATH (Node 22+ required for live WASM E2E)" >&2
  exit 1
fi

echo "==> Running Node $(node --version) live WASM E2E suite..."
node "$E2E_SCRIPT" "$OUT_WASM"
