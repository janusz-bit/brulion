#!/usr/bin/env bash
# The gallery's semantic tree as an AT-SPI client (Orca, Accerciser) reads it: the gallery in a
# winit window on Xvfb, AccessKit's Linux adapter on a private session bus with at-spi2-core's
# accessibility bus and registry, pyatspi walking the tree (tests/atrament/freedesktop/
# atspi_tree.py, the C++ tst_atrament_atspi's reader), clicking a button and focusing a field
# through AT-SPI. Never on the user's screen or their accessibility bus. Prints the tree; fails
# when the gallery's landmarks are not in it.
#   rust/crates/atrament-winit/check-atspi.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out() { nix build "nixpkgs#$1^out" --no-link --print-out-paths 2>/dev/null | head -1; }
libs=""
for p in libx11 libxcursor libxrandr libxi libxcb libxkbcommon vulkan-loader wayland; do
    libs="$libs:$(out "$p")/lib"
done
(cd "$root/rust/atrament" && nix shell nixpkgs#cargo nixpkgs#rustc -c cargo build -q -p atrament-winit --example gallery)
gallery=$root/rust/atrament/target/debug/examples/gallery
xvfb=$(out xorg-server)/bin/Xvfb
export LD_LIBRARY_PATH="${libs#:}"
export VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-/run/opengl-driver/share/vulkan/icd.d/lvp_icd.x86_64.json}
cd "$root"
nix develop -c env GALLERY="$gallery" XVFB="$xvfb" ROOT="$root" LD_LIBRARY_PATH="$LD_LIBRARY_PATH" \
    VK_ICD_FILENAMES="$VK_ICD_FILENAMES" dbus-run-session -- bash "$here/atspi-session.sh"
