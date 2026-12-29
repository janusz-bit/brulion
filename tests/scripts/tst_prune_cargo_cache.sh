#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Unit tests for scripts/prune-cargo-cache.sh: verifies workspace crates, linked test binaries,
# incremental caches, and unpacked registry sources are removed while third-party compiled
# dependencies (.rlib, .rmeta, proc-macro .so, C build scripts, .crate archives) are preserved.
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
PRUNE="$ROOT/scripts/prune-cargo-cache.sh"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cargo_home="$work/cargo-home"
target="$work/rust/target"

mkdir -p \
  "$cargo_home/registry/cache/index.crates.io" \
  "$cargo_home/registry/index/index.crates.io" \
  "$cargo_home/registry/src/index.crates.io/serde-1.0" \
  "$cargo_home/git/db/foo" \
  "$cargo_home/git/checkouts/foo" \
  "$target/debug/deps" \
  "$target/debug/build/brulion-index/abc123/out" \
  "$target/debug/build/ring-deadbeef/out" \
  "$target/debug/.fingerprint/brulion-cli-1111" \
  "$target/debug/.fingerprint/serde-2222" \
  "$target/debug/incremental/foo" \
  "$target/debug/examples" \
  "$target/wasm32-unknown-unknown/release/deps"

# Files that MUST be deleted:
touch "$target/debug/brulion-cli-rs"
touch "$target/debug/deps/libbrulion_index-1234.rlib"
touch "$target/debug/deps/brulion_cli-5678.d"
printf '#!/bin/sh\n' > "$target/debug/deps/qt_oracle_vault-9999"
chmod +x "$target/debug/deps/qt_oracle_vault-9999"
printf '#!/bin/sh\n' > "$target/debug/build/brulion-index/abc123/out/qt_oracle_vault-9999"
chmod +x "$target/debug/build/brulion-index/abc123/out/qt_oracle_vault-9999"
touch "$target/debug/.fingerprint/brulion-cli-1111/invoked.timestamp"
touch "$target/debug/incremental/foo/dep-graph.bin"
touch "$target/debug/examples/demo"
touch "$target/wasm32-unknown-unknown/release/brulion_wasm.wasm"
touch "$target/wasm32-unknown-unknown/release/deps/libbrulion_wasm-abcd.rlib"
touch "$cargo_home/registry/src/index.crates.io/serde-1.0/lib.rs"
touch "$cargo_home/git/checkouts/foo/Cargo.toml"

# Files that MUST be preserved:
touch "$target/debug/deps/libserde-aaaa.rlib"
touch "$target/debug/deps/libserde-aaaa.rmeta"
printf '#!/bin/sh\n' > "$target/debug/deps/libserde_derive-bbbb.so"
chmod +x "$target/debug/deps/libserde_derive-bbbb.so"
touch "$target/debug/build/ring-deadbeef/out/libring_core.a"
touch "$target/debug/.fingerprint/serde-2222/lib-serde.json"
touch "$target/wasm32-unknown-unknown/release/deps/libwasmi-cccc.rlib"
touch "$cargo_home/registry/cache/index.crates.io/serde-1.0.crate"
touch "$cargo_home/registry/index/index.crates.io/.cache"
touch "$cargo_home/git/db/foo/HEAD"

CARGO_HOME="$cargo_home" bash "$PRUNE" "$target" "$work/nonexistent/target" > /dev/null

fail=0
assert_gone() {
  if [[ -e $1 ]]; then
    echo "FAIL: expected pruned: $1" >&2
    fail=1
  fi
}
assert_kept() {
  if [[ ! -e $1 ]]; then
    echo "FAIL: expected preserved: $1" >&2
    fail=1
  fi
}

assert_gone "$target/debug/brulion-cli-rs"
assert_gone "$target/debug/deps/libbrulion_index-1234.rlib"
assert_gone "$target/debug/deps/brulion_cli-5678.d"
assert_gone "$target/debug/deps/qt_oracle_vault-9999"
assert_gone "$target/debug/build/brulion-index"
assert_gone "$target/debug/.fingerprint/brulion-cli-1111"
assert_gone "$target/debug/incremental"
assert_gone "$target/debug/examples"
assert_gone "$target/wasm32-unknown-unknown/release/brulion_wasm.wasm"
assert_gone "$target/wasm32-unknown-unknown/release/deps/libbrulion_wasm-abcd.rlib"
assert_gone "$cargo_home/registry/src"
assert_gone "$cargo_home/git/checkouts"

assert_kept "$target/debug/deps/libserde-aaaa.rlib"
assert_kept "$target/debug/deps/libserde-aaaa.rmeta"
assert_kept "$target/debug/deps/libserde_derive-bbbb.so"
assert_kept "$target/debug/build/ring-deadbeef/out/libring_core.a"
assert_kept "$target/debug/.fingerprint/serde-2222/lib-serde.json"
assert_kept "$target/wasm32-unknown-unknown/release/deps/libwasmi-cccc.rlib"
assert_kept "$cargo_home/registry/cache/index.crates.io/serde-1.0.crate"
assert_kept "$cargo_home/registry/index/index.crates.io/.cache"
assert_kept "$cargo_home/git/db/foo/HEAD"

# Reject missing arguments cleanly.
if bash "$PRUNE" 2> /dev/null; then
  echo "FAIL: expected non-zero exit with no arguments" >&2
  fail=1
fi

[[ $fail -eq 0 ]] || exit 1
echo "PASS: tst_prune_cargo_cache.sh"
