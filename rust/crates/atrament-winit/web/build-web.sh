#!/usr/bin/env bash
# The gallery for the browser: examples/gallery.rs built for wasm32-unknown-unknown (release),
# its JS glue by wasm-bindgen (the CLI of the lock's version, from Nix), and index.html — a static
# site in rust/target-cross/web-gallery (or $1). Serve it over http (`check-web.mjs` does).
# The cross toolchain: fenix's stable Rust with the wasm32 std (a flake in $ATRAMENT_TOOLCHAIN, or
# the one this script writes under the target folder).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
rust=$(cd "$here/../../.." && pwd)
out=${1:-$rust/target-cross/web-gallery}
toolchain=${ATRAMENT_TOOLCHAIN:-}
if [ -z "$toolchain" ]; then
    flake=$rust/target-cross/toolchain
    mkdir -p "$flake"
    cat >"$flake/flake.nix" <<'NIX'
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.fenix.url = "github:nix-community/fenix";
  inputs.fenix.inputs.nixpkgs.follows = "nixpkgs";
  outputs = { fenix, ... }: let f = fenix.packages.x86_64-linux; in {
    packages.x86_64-linux.default = f.combine [
      f.stable.cargo f.stable.rustc f.stable.rust-std
      f.targets.wasm32-unknown-unknown.stable.rust-std
      f.targets.x86_64-pc-windows-gnu.stable.rust-std
      f.targets.aarch64-linux-android.stable.rust-std
      f.targets.x86_64-linux-android.stable.rust-std
    ];
  };
}
NIX
    toolchain=$(nix build "path:$flake" --no-link --print-out-paths)
fi
version=$(sed -n '/^name = "wasm-bindgen"$/{n;s/^version = "\(.*\)"/\1/p}' "$rust/atrament/Cargo.lock")
bindgen=$(nix build "nixpkgs#wasm-bindgen-cli_${version//./_}" --no-link --print-out-paths)
cd "$rust/atrament"  # the atrament-rs workspace (docs/RUST.md P16)
CARGO_TARGET_DIR=$rust/target-cross PATH="$toolchain/bin:$PATH" \
    cargo build -q --release -p atrament-winit --example gallery --target wasm32-unknown-unknown
mkdir -p "$out"
"$bindgen/bin/wasm-bindgen" --target web --no-typescript --out-dir "$out" --out-name gallery \
    "$rust/target-cross/wasm32-unknown-unknown/release/examples/gallery.wasm"
cp "$here/index.html" "$out/index.html"
echo "$out: $(du -sh "$out" | cut -f1) ($(du -h "$out/gallery_bg.wasm" | cut -f1) of wasm)"
