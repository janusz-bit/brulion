#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Prunes workspace crate artifacts, linked test/app binaries, incremental caches, and unpacked
# Cargo registry sources before `actions/cache/save` so compiled third-party dependencies remain
# cached while keeping total repository Actions cache well below GitHub's 10 GB eviction cap.
#
# Usage:
#   scripts/prune-cargo-cache.sh <target-dir> [target-dir ...]
set -euo pipefail

if [[ $# -eq 0 ]]; then
  echo "usage: $0 <target-dir> [target-dir ...]" >&2
  exit 2
fi

shopt -s nullglob

prune_profile() {
  local prof=$1
  [[ -d $prof ]] || return 0

  rm -rf "$prof/incremental" "$prof/examples"

  # Top-level built binaries and libraries (brulion, brulion-cli-rs, brulion_wasm.wasm, etc.).
  local f
  for f in "$prof"/*; do
    [[ -f $f ]] && rm -f "$f"
  done

  # Inside deps/: drop workspace brulion-* artifacts, dep-info files, Windows executables/PDBs,
  # and any linked Unix test/app executables while keeping third-party .rlib/.rmeta/.so/.dylib/.a.
  if [[ -d "$prof/deps" ]]; then
    for f in "$prof/deps"/*; do
      [[ -f $f ]] || continue
      local base=${f##*/}
      case "$base" in
        *brulion* | *.d | *.exe | *.pdb)
          rm -f "$f"
          ;;
        *.so | *.dylib | *.dll | *.rlib | *.rmeta | *.a | *.lib)
          ;;
        *)
          if [[ -x $f ]]; then
            rm -f "$f"
          fi
          ;;
      esac
    done
  fi

  # Inside build/ and .fingerprint/: drop workspace brulion-* entries (including Cargo's per-crate
  # integration test binary directories) while keeping third-party C/C++ build-script outputs.
  if [[ -d "$prof/build" ]]; then
    rm -rf "$prof/build"/brulion-* "$prof/build"/brulion_*
  fi
  if [[ -d "$prof/.fingerprint" ]]; then
    rm -rf "$prof/.fingerprint"/brulion-* "$prof/.fingerprint"/brulion_*
  fi
}

for target_dir in "$@"; do
  [[ -d $target_dir ]] || continue
  for prof in "$target_dir"/debug "$target_dir"/release "$target_dir"/*/debug "$target_dir"/*/release; do
    prune_profile "$prof"
  done
  du -sh "$target_dir" 2> /dev/null || true
done

# Unpacked crate sources and git checkouts are regenerated in seconds from registry/cache and git/db.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rm -rf "$cargo_home/registry/src" "$cargo_home/git/checkouts"
