#!/usr/bin/env bash
# The core alone in the browser (docs/ATRAMENT.md "M5 in the browser", step 1): every core library
# linked whole into brulion-core-probe (tests/bench/web/coreprobe) with Qt for WebAssembly's QtCore,
# QtNetwork and QtGui, then its size raw / gzip / brotli and by library
# (scripts/wasm-size-by-library.py) — the upper bound of the core's part of a first visit.
#
#   scripts/web-core-probe.sh [--build-dir DIR]          # default build-web-core-probe
#
# The toolchains of scripts/wasm-build.sh (EMSDK, QT_WASM, QT_HOST; its --setup installs them);
# on NixOS inside the same nix shell with nix-ld's libraries for Qt's prebuilt host tools.
set -euo pipefail
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
cd "$(dirname "$script")/.."
build='build-web-core-probe'
while (($#)); do
    case "$1" in
    --build-dir) build=$2; shift 2 ;;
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
    exec nix shell nixpkgs#cmake nixpkgs#ninja nixpkgs#python3 nixpkgs#brotli --command bash "$script" --build-dir "$build"
fi

# shellcheck disable=SC1091
EMSDK_QUIET=1 source "$EMSDK/emsdk_env.sh" >/dev/null
if [[ ! -f $build/build.ninja ]]; then
    cmake -S . -B "$build" -G Ninja -DCMAKE_TOOLCHAIN_FILE="$QT_WASM/lib/cmake/Qt6/qt.toolchain.cmake" \
        -DCMAKE_BUILD_TYPE=MinSizeRel -DQT_HOST_PATH="$QT_HOST" -DBRULION_BUILD_APP=OFF \
        -DBRULION_ATRAMENT=OFF -DBRULION_WEB_CORE_PROBE=ON >&2
fi
nice cmake --build "$build" --target brulion-core-probe brulion-core-probe-reached -j"${JOBS:-8}" >&2
# Both probes: every function kept (the upper bound), and what a notebook's opening reaches (the
# lower), each measured without its names (what a release ships).
for probe in brulion-core-probe brulion-core-probe-reached; do
    wasm=$(find "$build" -name "$probe.wasm" | head -1)
    echo "== $probe"
    python3 -I scripts/wasm-size-by-library.py "$wasm" --libs "$build" "$QT_WASM/lib" --stripped "$build/$probe-stripped.wasm"
    echo "$probe.wasm without names: $(stat -c%s "$build/$probe-stripped.wasm") B raw," \
        "$(gzip -9c "$build/$probe-stripped.wasm" | wc -c) B gzip, $(brotli -c -q 11 "$build/$probe-stripped.wasm" | wc -c) B brotli"
done
