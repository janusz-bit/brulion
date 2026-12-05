#!/usr/bin/env bash
# atrament-rs on Windows from Linux: cross-built for x86_64-pc-windows-gnu (fenix's stable Rust,
# mingw-w64's GCC from Nix as the linker) and run under Wine on a private Xvfb, never on anyone's
# screen (the C++ Win32 loop's way, scripts/atrament-win32-cross.sh):
#   1. the framework's tests (base, scene, raster, layout, text, ui, image, the host's pure parts);
#   2. the gallery through the winit host (Win32 windows, wgpu) with --check: on Vulkan (Wine's
#      winevulkan on the host's lavapipe) and on D3D12 (Wine's vkd3d), GPU against CPU;
#   3. the services example: what the app copies is read back from Windows' clipboard;
#   4. the file dialog (tests/windows_dialog.rs, also among 1.'s): chosen, cancelled, saved.
# The real check is MSVC on Windows: .github/workflows/atrament-rs-windows.yml (by hand).
# Run from anywhere: rust/crates/atrament-winit/check-windows.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
rust=$(cd "$here/../.." && pwd)
out() { nix build "nixpkgs#$1^out" --no-link --print-out-paths 2>/dev/null | head -1; }
toolchain=${ATRAMENT_TOOLCHAIN:-}
if [ -z "$toolchain" ]; then
    # (The flake build-web.sh writes: fenix's stable with the wasm32, windows-gnu and android std.)
    "$here/web/build-web.sh" >/dev/null 2>&1 || true
    toolchain=$(nix build "path:$rust/target-cross/toolchain" --no-link --print-out-paths)
fi
cc=$(out pkgsCross.mingwW64.stdenv.cc)
mcf=$(out pkgsCross.mingwW64.windows.mcfgthreads)
pthreads=$(out pkgsCross.mingwW64.windows.pthreads)
export PATH="$toolchain/bin:$cc/bin:$PATH"
export CARGO_TARGET_DIR=$rust/target-cross
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-L $mcf/lib -L $pthreads/lib"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine
export WINEPREFIX=${WINEPREFIX:-$HOME/.cache/brulion-wine-rs} WINEDEBUG=${WINEDEBUG:--all} WINEDLLOVERRIDES=winedbg.exe=d
export VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-/run/opengl-driver/share/vulkan/icd.d/lvp_icd.x86_64.json}
export LD_LIBRARY_PATH=$(out vulkan-loader)/lib
unset WAYLAND_DISPLAY DISPLAY
work=$(mktemp -d /tmp/atr-win.XXXXXX)
pids=()
cleanup() {
    wineserver -k 2>/dev/null || true
    for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
    rm -rf "$work"
}
trap cleanup EXIT
"$(out xorg-server)/bin/Xvfb" -displayfd 5 -screen 0 1600x1200x24 -nolisten tcp 5>"$work/display" >/dev/null 2>&1 &
pids+=($!)
for _ in $(seq 1 200); do [ -s "$work/display" ] && break; sleep 0.05; done
export DISPLAY=:$(cat "$work/display")
cd "$rust/atrament"  # the atrament-rs workspace (docs/RUST.md P16)
target=x86_64-pc-windows-gnu
echo "1. the framework's tests under Wine:"
cargo test -q --target $target -p atrament-base -p atrament-scene -p atrament-raster -p atrament-layout \
    -p atrament-text -p atrament-ui -p atrament-image -p atrament-winit \
    2>&1 | grep -E "^test result|FAILED|panicked" | awk '{ if ($1 == "test") { p += $4; f += $6 } else print } END { print "   " p " passed, " f " failed" }'
cargo build -q --target $target -p atrament-winit --example gallery --example services
exe=$CARGO_TARGET_DIR/$target/debug/examples
fail=0
echo "2. the gallery through the winit host (Win32, wgpu):"
for backend in vulkan dx12; do
    if line=$(WGPU_BACKEND=$backend timeout 300 wine "$exe/gallery.exe" --check --size 1280x800 2>/dev/null | tail -1); then
        echo "   $backend: $line"
    else
        echo "   FAIL $backend: $line"
        fail=1
    fi
done
echo "3. the clipboard (Win32's, through clipboard-win):"
# (Wine's clipboard reaches X11 only with its desktop's clipboard manager running: a round trip
# through the Win32 API within the app here; the MSVC job on Windows does the same.)
touch "$work/go"
WGPU_BACKEND=vulkan timeout 120 wine "$exe/services.exe" --copy "skopiowane: zażółć" --wait "$work/go" \
    >"$work/svc.out" 2>/dev/null || true
got=$(sed -n 's/^clipboard: //p' "$work/svc.out" | tr -d '\r')
[ "$got" == "skopiowane: zażółć" ] && echo "   ok  the app's copy, read back from Windows' clipboard" ||
    { echo "   FAIL the app's copy read back: '$got'"; fail=1; }
echo "4. the file dialog (IFileOpenDialog, IFileSaveDialog):"
if cargo test -q --target $target -p atrament-winit --test windows_dialog >"$work/dialog.out" 2>&1; then
    echo "   ok  a file chosen by its name, a cancel, a save as a name"
else
    echo "   FAIL the file dialog:"; tail -15 "$work/dialog.out"; fail=1
fi
exit $fail
