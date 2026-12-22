#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# The Rust rust/rust-toolchain.toml names, through rustup, for the builds outside Nix (CI's jobs,
# the AppImage's containers, the Android and browser scripts; docs/RUST.md, Phase 0): rustup itself
# first when it is missing (rustup-init of a pinned release, its SHA-256 checked), then the
# toolchain with its components and the standard libraries of the targets given. Nix builds take
# the flake's Rust instead (nix develop has every target).
#
#   scripts/rust-setup.sh                               the host's target
#   scripts/rust-setup.sh wasm32-unknown-emscripten     … and another target's standard library
#
# Under GitHub Actions the folder of cargo and rustc goes to GITHUB_PATH; elsewhere it is printed
# (add it to PATH: export PATH="$HOME/.cargo/bin:$PATH").
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)

# rustup's release (bump the three SHA-256 together: https://static.rust-lang.org/rustup/archive/
# <version>/<triple>/rustup-init.sha256).
RUSTUP_VERSION=1.29.3
# (No associative array: macOS has bash 3.2 and no other one on every CI image.)
rustup_sha256() {
  case "$1" in
    x86_64-unknown-linux-gnu) echo b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55 ;;
    aarch64-unknown-linux-gnu) echo 9f608c142e0e38a78957d0661ba1dfaf0b6fb37184cfaa4b9a0aa57af6184282 ;;
    x86_64-pc-windows-msvc) echo 38027d51d69a5d05493627a0634dbea52d6cd793c8f072d2373d3f4163eec7db ;;
    *) echo "no checksum of rustup-init for $1" ;;
  esac
}

toolchain_file=$root/rust/rust-toolchain.toml
channel=$(sed -nE 's/^channel *= *"([^"]+)".*/\1/p' "$toolchain_file")
components=$(sed -nE 's/^components *= *\[(.*)\].*/\1/p' "$toolchain_file" | tr -d '" ')
[[ -n $channel ]] || {
  echo "rust-setup: no channel in $toolchain_file" >&2
  exit 1
}

cargo_home=${CARGO_HOME:-$HOME/.cargo}
bin=$cargo_home/bin
export PATH="$bin:$PATH"

if ! command -v rustup >/dev/null; then
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) host=x86_64-unknown-linux-gnu ;;
    Linux-aarch64 | Linux-arm64) host=aarch64-unknown-linux-gnu ;;
    MINGW* | MSYS* | CYGWIN*) host=x86_64-pc-windows-msvc ;;
    *)
      echo "rust-setup: no rustup and no pinned rustup-init for $(uname -s) $(uname -m): install rustup (https://rustup.rs)" >&2
      exit 1
      ;;
  esac
  exe=rustup-init
  [[ $host == *windows* ]] && exe=rustup-init.exe
  dir=$(mktemp -d)
  trap 'rm -rf "$dir"' EXIT
  echo "rust-setup: rustup $RUSTUP_VERSION for $host"
  curl --proto '=https' --tlsv1.2 -fsSL -o "$dir/$exe" \
    "https://static.rust-lang.org/rustup/archive/$RUSTUP_VERSION/$host/$exe"
  echo "$(rustup_sha256 "$host")  $dir/$exe" | sha256sum -c - >/dev/null || {
    echo "rust-setup: rustup-init's SHA-256 is not the pinned one" >&2
    exit 1
  }
  chmod +x "$dir/$exe"
  "$dir/$exe" -y --no-modify-path --profile minimal --default-toolchain none
fi

args=(toolchain install "$channel" --profile minimal)
[[ -z $components ]] || args+=(--component "$components")
for target in "$@"; do
  args+=(--target "$target")
done
rustup "${args[@]}"
# (Run in rust/: rustup takes the version from rust-toolchain.toml there.)
(cd "$root/rust" && rustc --version && cargo --version)

if [[ -n ${GITHUB_PATH:-} ]]; then
  # (Windows' Git Bash: the folder as Windows writes it, for the other shells' steps.)
  if command -v cygpath >/dev/null; then bin=$(cygpath -w "$bin"); fi
  echo "$bin" >>"$GITHUB_PATH"
else
  echo "rust-setup: cargo and rustc are in $bin"
fi
