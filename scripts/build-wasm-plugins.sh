#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Compiles Brulion's built-in Rust WebAssembly plugins (`plugins/`) for `wasm32-unknown-unknown`
# and stages optimized `.wasm` binaries into `rust/crates/brulion-wasm-plugins/builtin/`.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
plugins_dir="$root/plugins"
out_dir="$root/rust/crates/brulion-wasm-plugins/builtin"
mkdir -p "$out_dir"

BUILTINS=(nawyki silownia fiszki asystent)
BUILT_ANY=0

for pkg in "${BUILTINS[@]}"; do
  if [[ -d "$plugins_dir/$pkg" ]]; then
    echo "[build-wasm-plugins] building $pkg (wasm32-unknown-unknown, release)"
    (cd "$plugins_dir" && cargo build --release --target wasm32-unknown-unknown -p "$pkg")
    wasm_src="$plugins_dir/target/wasm32-unknown-unknown/release/${pkg//-/_}.wasm"
    wasm_dst="$out_dir/${pkg}.wasm"
    cp "$wasm_src" "$wasm_dst"
    if [[ "${BRULION_WASM_OPT:-1}" != "0" ]] && command -v wasm-opt >/dev/null 2>&1; then
      wasm-opt -Os \
        --enable-bulk-memory \
        --enable-nontrapping-float-to-int \
        --enable-sign-ext \
        --enable-mutable-globals \
        --enable-reference-types \
        --enable-multivalue \
        -o "${wasm_dst}.opt" "$wasm_dst"
      mv -f "${wasm_dst}.opt" "$wasm_dst"
    fi
    raw_size=$(wc -c < "$wasm_dst")
    gz_size=$(gzip -c "$wasm_dst" | wc -c)
    echo "[build-wasm-plugins]   -> $wasm_dst (${raw_size} B raw, ${gz_size} B gzip)"
    BUILT_ANY=1
  fi
done

if [[ -d "$plugins_dir/example-hello" ]]; then
  echo "[build-wasm-plugins] building example-hello (test fixture)"
  (cd "$plugins_dir" && cargo build --release --target wasm32-unknown-unknown -p example-hello)
  fixture_dir="$root/rust/crates/brulion-wasm-plugins/tests/fixtures"
  mkdir -p "$fixture_dir"
  cp "$plugins_dir/target/wasm32-unknown-unknown/release/example_hello.wasm" \
    "$fixture_dir/example_hello.wasm"
  raw_size=$(wc -c < "$fixture_dir/example_hello.wasm")
  echo "[build-wasm-plugins]   -> $fixture_dir/example_hello.wasm (${raw_size} B raw)"
fi

if [[ "$BUILT_ANY" == "0" ]]; then
  echo "[build-wasm-plugins] no built-in plugin crates found under $plugins_dir" >&2
  exit 1
fi
