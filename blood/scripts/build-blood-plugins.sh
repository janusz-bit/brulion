#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BLOOD_DIR="$ROOT/blood"
PLUGINS_DIR="$BLOOD_DIR/wasm-plugins"
OUT_DIR="$PLUGINS_DIR/build"
E2E_SCRIPT="$PLUGINS_DIR/test-blood-plugins-wasm.mjs"
RUST_BUILTIN_DIR="$ROOT/rust/crates/brulion-wasm-plugins/builtin"

STAGE_DIR="$(mktemp -d /tmp/blood-wasm-plugins-stage.XXXXXX)"
DB_DIR="${BLOOD_WASM_PLUGINS_DB:-/tmp/blood-db-wasm-plugins.$$}"

cleanup() {
  rm -rf "$STAGE_DIR" "$DB_DIR" /tmp/blood-db-wasm-plugins*
}
trap cleanup EXIT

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
echo "==> Staging isolated Blood workspace (zero brulion_shell coupling)..."

mkdir -p "$STAGE_DIR/packages" "$STAGE_DIR/wasm-plugins"
UPSTREAM_PKGS=(
  brulion_vault
  brulion_dates
  brulion_calc
  brulion_markdown
  brulion_index
  brulion_fsrs
  brulion_gym
  brulion_plugin_sdk
  brulion_plugins_builtin
)
for pkg in "${UPSTREAM_PKGS[@]}"; do
  cp -a "$BLOOD_DIR/packages/$pkg" "$STAGE_DIR/packages/$pkg"
done

LOCAL_PKGS=(
  abi
  relink
  nawyki
  silownia
  fiszki
  asystent
)
for pkg in "${LOCAL_PKGS[@]}"; do
  cp -a "$PLUGINS_DIR/$pkg" "$STAGE_DIR/wasm-plugins/$pkg"
done

# Minimal clean lockfile pinning only `verify` (test-only) so `blood check/test` needs no network.
cat > "$STAGE_DIR/package.lock" <<'EOF'
Lock {
  deps: [
    LockedDep {
      name: "verify"
      url: "https://github.com/anomalyco/blood.git"
      version: "0.1.0"
      ref: "refs/tags/v0.0.28"
      commit: "c3b7430d145ebedb7248e0b92a86780d14c8c211"
      hash: "blake3:11a28cbf2cb3c2915410378eaa02fb52e521b58189988a679ef5468294e0ca1f"
      path: "pkg/verify"
      test_only: true
    }
  ]
}
EOF

cat > "$STAGE_DIR/workspace.blood" <<'EOF'
Workspace {
    toolchain: "0.0.28"
    members: [
        "packages/brulion_vault"
        "packages/brulion_dates"
        "packages/brulion_calc"
        "packages/brulion_markdown"
        "packages/brulion_index"
        "packages/brulion_fsrs"
        "packages/brulion_gym"
        "packages/brulion_plugin_sdk"
        "packages/brulion_plugins_builtin"
        "wasm-plugins/abi"
        "wasm-plugins/relink"
        "wasm-plugins/nawyki"
        "wasm-plugins/silownia"
        "wasm-plugins/fiszki"
        "wasm-plugins/asystent"
    ]
}
EOF

echo "==> Typechecking, linting & testing isolated WASM plugin packages..."
(
  cd "$STAGE_DIR"
  blood --db "$DB_DIR" check \
    brulion_wasm_plugin_abi \
    brulion_wasm_relink \
    brulion_plugin_nawyki \
    brulion_plugin_silownia \
    brulion_plugin_fiszki \
    brulion_plugin_asystent
  blood --db "$DB_DIR" lint \
    brulion_wasm_plugin_abi \
    brulion_wasm_relink \
    brulion_plugin_nawyki \
    brulion_plugin_silownia \
    brulion_plugin_fiszki \
    brulion_plugin_asystent
  blood --db "$DB_DIR" test brulion_wasm_relink
)

RELINK_BIN="$OUT_DIR/brulion-wasm-relink"
echo "==> Building pure-Blood WASM Section-2 import relinker CLI..."
(
  cd "$STAGE_DIR"
  blood --db "$DB_DIR" build brulion_wasm_relink.main --opt=2 -o "$RELINK_BIN"
)

PLUGINS=(nawyki silownia fiszki asystent)
echo "==> Compiling all 4 pure-Blood WASM ABI v1 plugins (BLOOD_CPU=-mno-simd128 --opt=z --lto=full)..."
for id in "${PLUGINS[@]}"; do
  RAW_WASM="$OUT_DIR/${id}.raw.wasm"
  FINAL_WASM="$OUT_DIR/${id}.wasm"
  (
    cd "$STAGE_DIR"
    BLOOD_CPU=-mno-simd128 blood --db "$DB_DIR" build "brulion_plugin_${id}" \
      --target wasm32-unknown \
      --emit cdylib \
      --opt=z \
      --lto=full \
      -o "$RAW_WASM"
  )
  "$RELINK_BIN" "$RAW_WASM" "$FINAL_WASM"
  rm -f "$RAW_WASM"
done

echo ""
echo "==> Built Pure-Blood WASM ABI v1 Plugins vs Rust Builtins:"
printf "    %-14s %10s %10s %10s %10s  %s\n" "Plugin" "Blood raw" "Blood gz9" "Rust raw" "Rust gz9" "Blood SHA-256"
for id in "${PLUGINS[@]}"; do
  FINAL_WASM="$OUT_DIR/${id}.wasm"
  RUST_WASM="$RUST_BUILTIN_DIR/${id}.wasm"
  B_RAW="$(wc -c < "$FINAL_WASM" | tr -d ' ')"
  B_GZ="$(gzip -9 -c "$FINAL_WASM" | wc -c | tr -d ' ')"
  SHA="$(sha256sum "$FINAL_WASM" | awk '{print $1}')"
  if [[ -f "$RUST_WASM" ]]; then
    R_RAW="$(wc -c < "$RUST_WASM" | tr -d ' ')"
    R_GZ="$(gzip -9 -c "$RUST_WASM" | wc -c | tr -d ' ')"
  else
    R_RAW="-"
    R_GZ="-"
  fi
  printf "    %-14s %10s %10s %10s %10s  %s\n" "${id}.wasm" "$B_RAW" "$B_GZ" "$R_RAW" "$R_GZ" "$SHA"
done
echo ""

if [[ "${1:-}" == "--build-only" ]]; then
  exit 0
fi

if ! command -v node >/dev/null 2>&1; then
  echo "error: node not found on PATH (Node 22+ required for live WASM ABI v1 E2E)" >&2
  exit 1
fi

echo "==> Running Node $(node --version) live WASM Plugin ABI v1 E2E suite..."
node "$E2E_SCRIPT" "$OUT_DIR"
