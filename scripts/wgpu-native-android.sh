#!/usr/bin/env bash
# wgpu-native for Android — the WebGPU implementation Atrament's GPU renderer links there
# (docs/ATRAMENT.md "The standalone GPU renderer"): the pinned release built from source with only
# the Vulkan backend and WGSL (no OpenGL ES, no SPIR-V/GLSL input, no D3D12/Metal), LTO, one codegen
# unit, opt-level s: 3.2 MB for arm64-v8a where the official build is 7.2 MB.
#
#   scripts/wgpu-native-android.sh [abi…]          (default: arm64-v8a x86_64)
#   BRULION_WGPU_BACKENDS=vulkan,gles scripts/wgpu-native-android.sh arm64-v8a
#                                                  (OpenGL ES too, for devices whose Vulkan is
#                                                   missing or weak: into <version>-gles/)
#
# Writes $BRULION_WGPU_NATIVE_DIR (default ~/.cache/brulion-wgpu-native)/<version>/<abi>/
#   include/webgpu/webgpu.h, include/webgpu/wgpu.h, lib/libwgpu_native.a, lib/libwgpu_native.so
# which a build takes as BRULION_WEBGPU_INCLUDE_DIR=…/include and BRULION_WEBGPU_LIBRARY=…/lib/<lib>.
# Idempotent: an ABI already built is left as it is (delete its folder to build it again).
# Needs: nix (the toolchain: nix/wgpu-native/flake.nix), the NDK of nix/android.nix
# (ANDROID_NDK_HOME, default ~/.cache/brulion-android-sdk/ndk/27.2.12479018).
set -euo pipefail
version=v29.0.1.1
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
backends="${BRULION_WGPU_BACKENDS:-vulkan}"
[[ "$backends" =~ ^[a-z]+(,[a-z]+)*$ ]] || { echo "wgpu-native-android: backends as vulkan,gles" >&2; exit 2; }
base="${BRULION_WGPU_NATIVE_DIR:-$HOME/.cache/brulion-wgpu-native}"
# The default (Vulkan only) in <version>/, other sets in <version>-<the others>/; one source tree.
suffix="$(tr ',' '\n' <<<"$backends" | grep -vx vulkan | paste -sd- || true)"
out="$base/$version${suffix:+-$suffix}"
src="$base/$version/src"
ndk="${ANDROID_NDK_HOME:-$HOME/.cache/brulion-android-sdk/ndk/27.2.12479018}"
abis=("$@")
[[ ${#abis[@]} -gt 0 ]] || abis=(arm64-v8a x86_64)
[[ -d "$ndk" ]] || { echo "wgpu-native-android: no NDK at $ndk (ANDROID_NDK_HOME)" >&2; exit 2; }

declare -A triple=([arm64-v8a]=aarch64-linux-android [armeabi-v7a]=armv7-linux-androideabi [x86_64]=x86_64-linux-android)
if [[ ! -d "$src/.git" ]]; then
  git clone -q --depth 1 --branch "$version" --recurse-submodules --shallow-submodules \
    https://github.com/gfx-rs/wgpu-native.git "$src"
fi
for abi in "${abis[@]}"; do
  t="${triple[$abi]:-}"
  [[ -n "$t" ]] || { echo "wgpu-native-android: unknown ABI $abi" >&2; exit 2; }
  dest="$out/$abi"
  if [[ -f "$dest/lib/libwgpu_native.a" ]]; then
    echo "wgpu-native-android: $abi already built ($dest)"
    continue
  fi
  nix develop "$root/nix/wgpu-native" -c bash -c "
    set -euo pipefail
    cd '$src'
    export ANDROID_NDK_HOME='$ndk'
    CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=s \
      CARGO_PROFILE_RELEASE_STRIP=true \
      cargo ndk -t '$abi' -P 26 build --release --no-default-features --features wgsl,$backends
    mkdir -p '$dest/lib' '$dest/include/webgpu'
    cp target/$t/release/libwgpu_native.a target/$t/release/libwgpu_native.so '$dest/lib/'
    cp ffi/webgpu-headers/webgpu.h ffi/wgpu.h '$dest/include/webgpu/'
  "
  echo "wgpu-native-android: $abi → $dest ($(stat -c %s "$dest/lib/libwgpu_native.so") bytes, shared)"
done
