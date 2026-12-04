#!/usr/bin/env bash
# The gallery's window on X11 (Xvfb) and Wayland (weston's headless backend), never on the screen
# of whoever runs it: examples/<example>.rs --check (the gallery by default) opens the window through the host, presents a frame through wgpu
# on its surface, draws the frame again offscreen and with the CPU renderer and compares them.
# lavapipe by default (VK_ICD_FILENAMES); run from anywhere: rust/crates/atrament-winit/check-window.sh [example]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../../atrament"  # the atrament-rs workspace (docs/RUST.md P16)
example=${1:-gallery}
out() { nix build "nixpkgs#$1^out" --no-link --print-out-paths 2>/dev/null | head -1; }
libs=""
for p in libx11 libxcursor libxrandr libxi libxcb libxkbcommon vulkan-loader wayland; do
    libs="$libs:$(out "$p")/lib"
done
export LD_LIBRARY_PATH="${libs#:}"
export VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-/run/opengl-driver/share/vulkan/icd.d/lvp_icd.x86_64.json}
unset WAYLAND_DISPLAY DISPLAY
nix shell nixpkgs#cargo nixpkgs#rustc -c cargo build -q -p atrament-winit --example "$example"
gallery=$PWD/target/debug/examples/$example

echo "X11 (Xvfb):"
PATH="$(out xorg-server)/bin:$(out xauth)/bin:$PATH" \
    "$(out xvfb-run)/bin/xvfb-run" -a -s '-screen 0 1280x1024x24' "$gallery" --check

echo "Wayland (weston, headless):"
runtime=$(mktemp -d /tmp/atr-wl.XXXXXX)
XDG_RUNTIME_DIR=$runtime "$(out weston)/bin/weston" --backend=headless --renderer=pixman \
    --socket=atrament --width=1024 --height=768 >"$runtime/weston.log" 2>&1 &
weston=$!
trap 'kill $weston 2>/dev/null; rm -rf "$runtime"' EXIT
for _ in $(seq 1 100); do [ -S "$runtime/atrament" ] && break; sleep 0.05; done
XDG_RUNTIME_DIR=$runtime WAYLAND_DISPLAY=atrament "$gallery" --check
