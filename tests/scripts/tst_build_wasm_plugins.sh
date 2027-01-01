#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Tests that scripts/build-wasm-plugins.sh is reproducible (docs/WASM-PLUGINS.md, "Rebuilding the
# Built-in WASM Plugins"): it copies the plugins/ workspace and the script into two checkouts at
# different paths (one with spaces and Polish letters in it), builds the built-in plugins in each
# with a CARGO_HOME of its own (empty: crates are fetched anew), and expects
#
#   * the five .wasm files and builtin/SOURCE_SHA256 of both builds to be the same, byte for byte;
#   * both to be the same as the repository's committed files (so the committed blobs are what
#     the committed sources give);
#   * no binary to hold a checkout's, a CARGO_HOME's or HOME's absolute path.
#
# It runs the real cargo (the toolchain of plugins/rust-toolchain.toml with the
# wasm32-unknown-unknown target: `nix develop`, or scripts/rust-setup.sh wasm32-unknown-unknown)
# and needs the network for the crates. CARGO_BUILD_JOBS limits the parallel jobs as usual.
#
# Usage: tests/scripts/tst_build_wasm_plugins.sh [repository root]
set -euo pipefail

root=$(cd -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../..}" && pwd -P)
command -v cargo >/dev/null || {
  echo "tst_build_wasm_plugins: cargo is not on PATH (nix develop, or scripts/rust-setup.sh wasm32-unknown-unknown)" >&2
  exit 2
}
command -v git >/dev/null || {
  echo "tst_build_wasm_plugins: git is not on PATH" >&2
  exit 2
}

crate=rust/crates/brulion-wasm-plugins
outputs=(
  "$crate/builtin/asystent.wasm"
  "$crate/builtin/fiszki.wasm"
  "$crate/builtin/nawyki.wasm"
  "$crate/builtin/silownia.wasm"
  "$crate/tests/fixtures/e2e_hooks.wasm"
  "$crate/tests/fixtures/e2e_smoke.wasm"
  "$crate/tests/fixtures/example_hello.wasm"
  "$crate/builtin/SOURCE_SHA256"
)

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

failed=0
pass() { printf 'PASS   : %s\n' "$1"; }
fail() {
  printf 'FAIL!  : %s\n' "$1"
  failed=$((failed + 1))
}
expect() { # <description> <command...>: the command succeeds
  local what=$1
  shift
  if "$@"; then pass "$what"; else fail "$what"; fi
}

# checkout <dir>: copies what the script reads (its tracked and new files, as they are on disk) to
# <dir>, without the built .wasm files and the manifest, which the build has to write itself.
checkout() {
  local dir=$1 rel
  mkdir -p -- "$dir"
  while IFS= read -r -d '' rel; do
    [[ -f $root/$rel ]] || continue # tracked, but deleted in the working tree
    mkdir -p -- "$dir/$(dirname -- "$rel")"
    cp -- "$root/$rel" "$dir/$rel"
  done < <(git -C "$root" ls-files -z --cached --others --exclude-standard -- \
    scripts/build-wasm-plugins.sh plugins "$crate/builtin" "$crate/tests/fixtures")
  for rel in "${outputs[@]}"; do rm -f -- "$dir/$rel"; done
}

# build <checkout> <CARGO_HOME>: runs the checkout's scripts/build-wasm-plugins.sh with that
# CARGO_HOME; its output goes to <checkout>.log.
build() {
  local dir=$1 home=$2
  echo "--- building in $dir (CARGO_HOME=$home)"
  if (cd -- "$dir" && CARGO_HOME=$home bash scripts/build-wasm-plugins.sh) >"$dir.log" 2>&1; then
    pass "the build in $dir succeeds"
  else
    fail "the build in $dir succeeds"
    sed 's/^/        | /' "$dir.log" | tail -n 30
  fi
}

# no_builder_path <file>: the file holds none of the checkouts', CARGO_HOMEs' or HOME's paths
# (it names those it holds).
no_builder_path() {
  local file=$1 path held=()
  for path in "$tmp" "$home_one" "$home_two" "${HOME:-/nonexistent-home}" "$root"; do
    if LC_ALL=C grep -aqF -- "$path" "$file"; then held+=("$path"); fi
  done
  ((${#held[@]} == 0)) && return 0
  printf '        | holds %s\n' "${held[@]}"
  return 1
}

# rustup's proxies look for their toolchains under RUSTUP_HOME, which defaults to a folder beside
# CARGO_HOME's default: keep it where it is when another CARGO_HOME is set.
if [[ -z ${RUSTUP_HOME-} && -d ${HOME:-/nonexistent}/.rustup ]]; then
  export RUSTUP_HOME=$HOME/.rustup
fi

one=$tmp/one/brulion
two="$tmp/druga ścieżka, z odstępami/a much longer path/brulion"
home_one=$tmp/cargo-home-one
home_two="$tmp/inny CARGO_HOME/.cargo"
checkout "$one"
checkout "$two"
build "$one" "$home_one"
build "$two" "$home_two"

echo "--- the two builds and the committed files"
for rel in "${outputs[@]}"; do
  expect "$rel: present in both builds" test -f "$one/$rel" -a -f "$two/$rel"
  expect "$rel: the same in both builds" cmp -s -- "$one/$rel" "$two/$rel"
  expect "$rel: the same as the committed file" cmp -s -- "$one/$rel" "$root/$rel"
done

echo "--- no builder's path in the binaries"
for rel in "${outputs[@]}"; do
  [[ $rel == *.wasm ]] || continue
  for dir in "$one" "$two"; do
    [[ -f $dir/$rel ]] || continue
    expect "$rel (built in $dir) holds no checkout's, CARGO_HOME's or HOME's path" no_builder_path "$dir/$rel"
  done
done

if ((failed)); then
  echo "tst_build_wasm_plugins: $failed check(s) failed" >&2
  echo "Rebuild with scripts/build-wasm-plugins.sh (inside nix develop) and commit the .wasm files and builtin/SOURCE_SHA256." >&2
  exit 1
fi
echo "tst_build_wasm_plugins: all checks passed"
