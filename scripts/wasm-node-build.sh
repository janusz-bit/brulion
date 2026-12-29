#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the standalone `brulion-wasm` module for Node 22 / Vitest integration tests (Phase F5).
#
# Uses `wasm-bindgen --target web` because `web/package.json` is `"type": "module"` and Vitest
# initializes the compiled `WebAssembly.Module` synchronously via `initSync({ module })`.
#
# Usage:
#   scripts/wasm-node-build.sh [OPTIONS]
#
# Options:
#   --dev           Build unoptimized debug WASM (default, faster iteration for Vitest)
#   --release       Build optimized release WASM
#   --out-dir DIR   Output directory (default: dist-wasm/node, covered by .gitignore)
#   -h, --help      Show this help text and exit
#
# Environment:
#   BRULION_WASM_BUILD_ID   Override stamped build id (default: <version>-<git-sha> or <version>)
#   OUT_DIR                 Default output directory when --out-dir is not passed
set -euo pipefail

caller_pwd=$PWD
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
root=$(cd "$(dirname "$script")/.." && pwd)

profile=debug
cargo_profile_flag=()
out_dir_arg=${OUT_DIR:-}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dev)
      profile=debug
      cargo_profile_flag=()
      shift
      ;;
    --release)
      profile=release
      cargo_profile_flag=(--release)
      shift
      ;;
    --out-dir)
      if [[ $# -lt 2 || -z "$2" ]]; then
        echo "wasm-node-build: --out-dir requires a directory argument" >&2
        exit 2
      fi
      out_dir_arg=$2
      shift 2
      ;;
    --out-dir=*)
      out_dir_arg=${1#--out-dir=}
      if [[ -z "$out_dir_arg" ]]; then
        echo "wasm-node-build: --out-dir requires a non-empty directory argument" >&2
        exit 2
      fi
      shift
      ;;
    -h | --help)
      awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$script"
      exit 0
      ;;
    *)
      echo "wasm-node-build: unknown option: $1 (try --help)" >&2
      exit 2
      ;;
  esac
done

log() {
  printf '\033[1m[wasm-node-build]\033[0m %s\n' "$*" >&2
}

die() {
  log "error: $*"
  exit 1
}

read_wasm_bindgen_version() {
  local lockfile="$root/src-wasm/Cargo.lock"
  [[ -f "$lockfile" ]] || die "missing lockfile: $lockfile"
  awk '
    /^\[\[package\]\][[:space:]]*$/ { in_pkg = 1; matched = 0; next }
    in_pkg && /^name[[:space:]]*=[[:space:]]*"/ {
      matched = ($0 ~ /^name[[:space:]]*=[[:space:]]*"wasm-bindgen"[[:space:]]*$/)
      next
    }
    in_pkg && matched && /^version[[:space:]]*=[[:space:]]*"/ {
      v = $0
      sub(/^version[[:space:]]*=[[:space:]]*"/, "", v)
      sub(/".*/, "", v)
      print v
      exit
    }
  ' "$lockfile"
}

read_crate_version() {
  local manifest="$root/src-wasm/Cargo.toml"
  [[ -f "$manifest" ]] || die "missing manifest: $manifest"
  awk '
    /^\[package\][[:space:]]*$/ { in_pkg = 1; next }
    /^\[/ { in_pkg = 0 }
    in_pkg && /^version[[:space:]]*=[[:space:]]*"/ {
      v = $0
      sub(/^version[[:space:]]*=[[:space:]]*"/, "", v)
      sub(/".*/, "", v)
      print v
      exit
    }
  ' "$manifest"
}

resolve_build_id() {
  local version=$1
  if [[ -n "${BRULION_WASM_BUILD_ID:-}" ]]; then
    if [[ ! "$BRULION_WASM_BUILD_ID" =~ ^[A-Za-z0-9._+-]+$ ]]; then
      die "invalid BRULION_WASM_BUILD_ID '${BRULION_WASM_BUILD_ID}': expected [A-Za-z0-9._+-]+"
    fi
    printf '%s\n' "$BRULION_WASM_BUILD_ID"
    return
  fi

  if command -v git >/dev/null 2>&1 && git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    local git_sha
    git_sha=$(git -C "$root" rev-parse --short=12 HEAD 2>/dev/null || true)
    if [[ -n "$git_sha" ]]; then
      printf '%s-%s\n' "$version" "$git_sha"
      return
    fi
  fi

  printf '%s\n' "$version"
}

wbg_version=$(read_wasm_bindgen_version)
[[ -n "$wbg_version" ]] || die "failed to determine wasm-bindgen version from src-wasm/Cargo.lock"

version=$(read_crate_version)
[[ -n "$version" ]] || die "failed to determine package version from src-wasm/Cargo.toml"

if [[ -z "$out_dir_arg" ]]; then
  out_dir="$root/dist-wasm/node"
elif [[ "$out_dir_arg" == /* ]]; then
  out_dir=$out_dir_arg
else
  out_dir="$caller_pwd/$out_dir_arg"
fi
out_dir=${out_dir%/}
[[ -n "$out_dir" && "$out_dir" != "/" ]] || die "refusing unsafe --out-dir: '${out_dir_arg}'"

command -v cargo >/dev/null 2>&1 || \
  die "cargo not found on PATH (run inside 'nix develop' or via scripts/rust-setup.sh wasm32-unknown-unknown)"

if ! command -v wasm-bindgen >/dev/null 2>&1; then
  die "wasm-bindgen CLI not found on PATH. Install exact version ${wbg_version} (matching src-wasm/Cargo.lock):
  cargo install --locked wasm-bindgen-cli --version ${wbg_version}
or download a prebuilt release binary from:
  https://github.com/wasm-bindgen/wasm-bindgen/releases/tag/${wbg_version}"
fi

wbg_cli_raw=$(wasm-bindgen --version 2>/dev/null || true)
wbg_cli_version=$(awk '{print $2}' <<<"$wbg_cli_raw")
if [[ -z "$wbg_cli_version" || "$wbg_cli_version" != "$wbg_version" ]]; then
  die "wasm-bindgen CLI version mismatch: found '${wbg_cli_raw:-<unknown>}', expected '${wbg_version}' (pinned in src-wasm/Cargo.lock).
Install the matching CLI version:
  cargo install --locked wasm-bindgen-cli --version ${wbg_version}"
fi

build_id=$(resolve_build_id "$version")

log "building brulion-wasm v${version} (profile=${profile}, build_id=${build_id}, wasm32-unknown-unknown, wasm-bindgen ${wbg_version})"
(
  cd "$root/src-wasm"
  BRULION_WASM_BUILD_ID="$build_id" \
    cargo build --manifest-path Cargo.toml --locked "${cargo_profile_flag[@]}" --target wasm32-unknown-unknown --lib
)

wasm_bin="$root/src-wasm/target/wasm32-unknown-unknown/${profile}/brulion_wasm.wasm"
[[ -s "$wasm_bin" ]] || die "expected WASM binary not found: $wasm_bin"

log "generating ES module bindings into $out_dir"
rm -rf "$out_dir"
mkdir -p "$out_dir"
wasm-bindgen --target web --out-dir "$out_dir" "$wasm_bin"
printf '%s\n' "$build_id" > "$out_dir/.build-id"

[[ -s "$out_dir/brulion_wasm.js" && -s "$out_dir/brulion_wasm_bg.wasm" ]] || \
  die "wasm-bindgen did not emit expected brulion_wasm.js and brulion_wasm_bg.wasm in $out_dir"

wasm_bytes=$(wc -c < "$out_dir/brulion_wasm_bg.wasm" | tr -d '[:space:]')
log "ready: $out_dir (brulion_wasm_bg.wasm=${wasm_bytes} bytes, build_id=${build_id})"
