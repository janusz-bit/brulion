#!/usr/bin/env bash
# The input method through a real compositor (tests/sway.rs): a headless sway with a virtual
# pointer and an input method (input-method-v2) as the seat's user, the field example on it through
# the winit host (its own text-input-v3 → imeedit → the input handler). Never on the screen of whoever
# runs it. Run from anywhere: rust/crates/atrament-winit/check-ime.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../../atrament"  # the atrament-rs workspace (docs/RUST.md P16)
out() { nix build "nixpkgs#$1^out" --no-link --print-out-paths 2>/dev/null | head -1; }
libs=""
for p in libxkbcommon vulkan-loader wayland; do
    libs="$libs:$(out "$p")/lib"
done
export LD_LIBRARY_PATH="${libs#:}"
export VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-/run/opengl-driver/share/vulkan/icd.d/lvp_icd.x86_64.json}
unset WAYLAND_DISPLAY DISPLAY
nix shell nixpkgs#cargo nixpkgs#rustc -c cargo build -q -p atrament-winit --example ime_field
export ATRAMENT_IME_APP=$PWD/target/debug/examples/ime_field
PATH="$(out sway)/bin:$PATH" nix shell nixpkgs#cargo nixpkgs#rustc -c \
    cargo test -p atrament-winit --test sway -- --nocapture
