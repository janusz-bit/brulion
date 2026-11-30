#!/usr/bin/env bash
# wgpu-native for Windows — the WebGPU implementation Atrament's GPU renderer links there
# (docs/ATRAMENT.md "The standalone GPU renderer"), built small as scripts/wgpu-native-android.sh
# builds Android's: the pinned release from source with only D3D12 and WGSL, LTO, one codegen
# unit, opt-level s (the official x86_64-msvc build, every backend: wgpu_native.dll 9.1 MB).
#
#   scripts/wgpu-native-windows.sh [out]       (on Windows, Git Bash, with cargo — GitHub's runners
#                                               have it — and MSVC)
#
# Writes <out> (default ./wgpu-native-windows)/include/webgpu/{webgpu.h,wgpu.h} and
# lib/{wgpu_native.dll,wgpu_native.dll.lib}: a build takes BRULION_WEBGPU_INCLUDE_DIR=<out>/include
# and BRULION_WEBGPU_LIBRARY=<out>/lib/wgpu_native.dll.lib, the program ships the DLL beside it.
# Without a GPU (CI's runners) the renderer asks for the fallback adapter: D3D12's WARP.
set -euo pipefail
version=v29.0.1.1
out="${1:-wgpu-native-windows}"
src="$out/src"
if [[ ! -d "$src/.git" ]]; then
  git clone -q --depth 1 --branch "$version" --recurse-submodules --shallow-submodules \
    https://github.com/gfx-rs/wgpu-native.git "$src"
fi
# Git Bash's /usr/bin/link (coreutils) comes before MSVC's link.exe on PATH: cargo gets MSVC's,
# the one beside cl.exe, by its full path.
if [[ -z "${CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER:-}" ]] && cl=$(command -v cl.exe); then
  CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER="$(dirname "$cl")/link.exe"
  export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER
fi
(
  cd "$src"
  CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=s \
    CARGO_PROFILE_RELEASE_STRIP=true \
    cargo build --release --target x86_64-pc-windows-msvc --no-default-features --features wgsl,dx12
)
mkdir -p "$out/lib" "$out/include/webgpu"
rel="$src/target/x86_64-pc-windows-msvc/release"
cp "$rel/wgpu_native.dll" "$rel/wgpu_native.dll.lib" "$out/lib/"
cp "$src/ffi/webgpu-headers/webgpu.h" "$src/ffi/wgpu.h" "$out/include/webgpu/"
echo "wgpu-native-windows: $(wc -c < "$out/lib/wgpu_native.dll") bytes → $out"
