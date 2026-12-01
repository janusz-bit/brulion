#!/usr/bin/env bash
# The core alone in the browser (docs/ATRAMENT.md "M5 in the browser", step 1): every core library
# linked whole into brulion-core-probe (tests/bench/web/coreprobe) with Qt for WebAssembly's QtCore,
# QtNetwork and QtGui, then its size raw / gzip / brotli and by library
# (scripts/wasm-size-by-library.py) — the upper bound of the core's part of a first visit.
#
#   scripts/web-core-probe.sh [--build-dir DIR]          # default build-web-core-probe
#   scripts/web-core-probe.sh --page [--build-dir DIR]   # step 2, default build-web-page-probe
#
# --page: brulion-page-probe (tests/bench/web/pageprobe) — the core as a notebook's opening reaches
# it with the editor's model and PageView drawn by Atrament's web platform, no Qt Quick; its size,
# its fonts' .data and the first visit's total.
#
# The toolchains of scripts/wasm-build.sh (EMSDK, QT_WASM, QT_HOST; its --setup installs them);
# on NixOS inside the same nix shell with nix-ld's libraries for Qt's prebuilt host tools.
set -euo pipefail
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
cd "$(dirname "$script")/.."
build=
page=
while (($#)); do
    case "$1" in
    --build-dir) build=$2; shift 2 ;;
    --page) page=1; shift ;;
    *) echo "web-core-probe: unknown option $1" >&2; exit 2 ;;
    esac
done
cache=${BRULION_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}}
EMSDK=${EMSDK:-$cache/brulion-emsdk/emsdk}
QT_ROOT=${QT_ROOT:-$cache/brulion-qt}
QT_WASM=${QT_WASM:-$QT_ROOT/6.12.0/wasm_singlethread}
QT_HOST=${QT_HOST:-$QT_ROOT/6.12.0/gcc_64}

if [[ -e /etc/NIXOS && -z ${BRULION_WASM_IN_NIX_SHELL:-} ]]; then
    libs=$(nix build --no-link --print-out-paths nixpkgs#glib.out nixpkgs#krb5.lib nixpkgs#brotli.lib \
        nixpkgs#keyutils.lib nixpkgs#libxkbcommon nixpkgs#libGL nixpkgs#libx11 nixpkgs#fontconfig.lib \
        nixpkgs#freetype nixpkgs#dbus.lib)
    ld_path=
    for p in $libs; do ld_path+="$p/lib:"; done
    export NIX_LD_LIBRARY_PATH="${ld_path}${NIX_LD_LIBRARY_PATH:-/run/current-system/sw/share/nix-ld/lib}"
    export BRULION_WASM_IN_NIX_SHELL=1
    exec nix shell nixpkgs#cmake nixpkgs#ninja nixpkgs#python3 nixpkgs#brotli --command bash "$script" \
        ${build:+--build-dir "$build"} ${page:+--page}
fi
if [[ -n $page ]]; then
    build=${build:-build-web-page-probe}
    # Drawn by Atrament's GPU renderer (WebGPU, WebGL2 where it is not; ?renderer=cpu the CPU's).
    options=(-DBRULION_ATRAMENT=ON -DBRULION_WEB_PAGE_PROBE=ON -DBRULION_ATRAMENT_WEBGPU_WEB=ON)
    probes=(brulion-page-probe)
else
    build=${build:-build-web-core-probe}
    options=(-DBRULION_ATRAMENT=OFF -DBRULION_WEB_CORE_PROBE=ON)
    probes=(brulion-core-probe brulion-core-probe-reached)
fi

# shellcheck disable=SC1091
EMSDK_QUIET=1 source "$EMSDK/emsdk_env.sh" >/dev/null
if [[ ! -f $build/build.ninja ]]; then
    cmake -S . -B "$build" -G Ninja -DCMAKE_TOOLCHAIN_FILE="$QT_WASM/lib/cmake/Qt6/qt.toolchain.cmake" \
        -DCMAKE_BUILD_TYPE=MinSizeRel -DQT_HOST_PATH="$QT_HOST" -DBRULION_BUILD_APP=OFF \
        "${options[@]}" >&2
else
    cmake -B "$build" "${options[@]}" >/dev/null # (a build dir from before an option was added)
fi
nice cmake --build "$build" --target "${probes[@]}" -j"${JOBS:-8}" >&2
# Both probes: every function kept (the upper bound), and what a notebook's opening reaches (the
# lower), each measured without its names (what a release ships).
for probe in "${probes[@]}"; do
    wasm=$(find "$build" -name "$probe.wasm" | head -1)
    echo "== $probe"
    python3 -I scripts/wasm-size-by-library.py "$wasm" --libs "$build" "$QT_WASM/lib" --stripped "$build/$probe-stripped.wasm"
    echo "$probe.wasm without names: $(stat -c%s "$build/$probe-stripped.wasm") B raw," \
        "$(gzip -9c "$build/$probe-stripped.wasm" | wc -c) B gzip, $(brotli -c -q 11 "$build/$probe-stripped.wasm" | wc -c) B brotli"
done
if [[ -n $page ]]; then
    # The site as a first visit downloads it (the module without names), in $build/page-site/:
    # tests/atrament/web/atrament-web.mjs --dist $build/page-site --bench --first-visit-only.
    out=$build/tests/bench/web/pageprobe
    site=$build/page-site
    rm -rf "$site" && mkdir -p "$site"
    cp "$out"/index.html "$out"/sw.js "$out"/qtloader.js "$out"/brulion-page-probe.{js,data} "$site"/
    cp -r "$out"/fonts "$site"/ # fetched after the first frame
    cp "$build/brulion-page-probe-stripped.wasm" "$site/brulion-page-probe.wasm"
    for f in "$site"/* "$site"/fonts/*/*; do
        [[ -f $f ]] || continue
        echo "$(basename "$f"): $(stat -c%s "$f") B raw, $(gzip -9c "$f" | wc -c) B gzip, $(brotli -c -q 11 "$f" | wc -c) B brotli"
    done
fi
