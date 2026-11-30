#!/usr/bin/env bash
# Atrament's gallery in the browser with no Qt (docs/ATRAMENT.md "M4, the browser"): Emscripten
# builds Atrament alone (scripts/atrament-cross: no Qt, no app) into build-atrament-web/; the site is
# its atrament/gallery/web/ (index.html, .js, .wasm, the fonts' .data), for any web server.
#
#   scripts/atrament-web-build.sh [--build-dir DIR] [--webgpu] [--check] [--bench [bench options…]]
#
#   --webgpu  with the WebGPU renderer (gpu/, BRULION_ATRAMENT_WEBGPU_WEB: Emscripten's emdawnwebgpu
#             port) into build-atrament-webgpu/; the page draws on the GPU unless ?renderer=cpu
#   --check   then the checks in headless Chromium (tests/atrament/web/atrament-web.mjs --check)
#   --bench   then the measurements (… --bench; the options after it go to the script)
#
# The emsdk of scripts/wasm-build.sh (EMSDK, default ~/.cache/brulion-emsdk/emsdk; its --setup
# installs it). Optimised for speed with WebAssembly SIMD (-O3 -msimd128: the CPU renderer's vector
# paths; docs/PERFORMANCE.md "Atrament in the browser").
set -euo pipefail
cd "$(dirname "$0")/.."
build='build-atrament-web'
webgpu=OFF
check=0
bench=()
while (($#)); do
    case "$1" in
    --build-dir) build=$2; shift 2 ;;
    --webgpu) webgpu=ON; build='build-atrament-webgpu'; shift ;;
    --check) check=1; shift ;;
    --bench) shift; bench=(--bench "$@"); break ;;
    *) echo "atrament-web-build: unknown option $1" >&2; exit 2 ;;
    esac
done
cache=${BRULION_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}}
EMSDK=${EMSDK:-$cache/brulion-emsdk/emsdk}
[[ -f $EMSDK/emsdk_env.sh ]] || { echo "atrament-web-build: no emsdk at $EMSDK (scripts/wasm-build.sh --setup)" >&2; exit 2; }
# shellcheck disable=SC1091
EMSDK_QUIET=1 source "$EMSDK/emsdk_env.sh" >/dev/null
flags=-msimd128
if [[ ! -f $build/build.ninja ]]; then
    emcmake cmake -S scripts/atrament-cross -B "$build" -G Ninja -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_C_FLAGS="$flags" -DCMAKE_CXX_FLAGS="$flags" -DCMAKE_EXE_LINKER_FLAGS="$flags" -DBRULION_WERROR=ON \
        -DBRULION_ATRAMENT_WEBGPU_WEB=$webgpu
fi
nice cmake --build "$build" -j"${JOBS:-8}" --target atrament-gallery-web
site=$build/atrament/gallery/web
echo "atrament-web-build: the site is $site"
run=()
((check)) && run+=(--check)
run+=("${bench[@]}")
if ((${#run[@]})); then
    node tests/atrament/web/atrament-web.mjs --dist "$site" "${run[@]}"
fi
