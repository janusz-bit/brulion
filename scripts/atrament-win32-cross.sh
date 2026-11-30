#!/usr/bin/env bash
# Atrament's Win32 platform cross-compiled on Linux and run under Wine (docs/ATRAMENT.md "M4,
# Win32"): mingw-w64's GCC from Nix builds Atrament alone (scripts/atrament-cross: no Qt, no app)
# into build-win32/, statically linked, so the .exe files need no DLL beside them.
#
#   scripts/atrament-win32-cross.sh [--build-dir DIR] [target…]     # build (default: all)
#   scripts/atrament-win32-cross.sh --run 'wine build-win32/…exe …'  # then run a command
#   scripts/atrament-win32-cross.sh --test                           # then tst_atrament_win32
#
# A command runs on a private Xvfb display of its own (started and stopped here), with Wine's
# prefix in ~/.cache/brulion-wine.
#
# The real check is the Windows job in CI (MSVC); this is the quick loop.
set -euo pipefail
cd "$(dirname "$0")/.."
build="build-win32"
run=
targets=()
while (($#)); do
    case "$1" in
    --build-dir) build=$2; shift 2 ;;
    --run) run=$2; shift 2 ;;
    --test) run="wine $build/tests/win32/tst_atrament_win32.exe"; shift ;;
    *) targets+=("$1"); shift ;;
    esac
done
# (GCC, not the Clang of the Linux builds: its -Wclass-memaccess warns of the raster's SIMD
# copies into pixels, which are trivially copyable but not trivial.)
# (GCC's threads on mingw-w64 in Nix are mcfgthread's: its headers and its static library.)
mcf=$(nix build --no-link --print-out-paths nixpkgs#pkgsCross.mingwW64.windows.mcfgthreads{,.dev} | tr '\n' ' ')
tools=(nixpkgs#cmake nixpkgs#ninja nixpkgs#pkgsCross.mingwW64.stdenv.cc)
# shellcheck disable=SC2016 # (expanded by the inner bash, inside the Nix shell: its arguments)
nix shell "${tools[@]}" -c bash -euo pipefail -c '
    build=$1; read -r lib dev <<<"$2"; shift 2
    if [[ ! -f $build/build.ninja ]]; then
        cmake -S scripts/atrament-cross -B "$build" -G Ninja -DCMAKE_BUILD_TYPE=${BUILD_TYPE:-Release} \
            -DCMAKE_TOOLCHAIN_FILE="$PWD/scripts/atrament-cross/mingw-w64.cmake" \
            -DCMAKE_C_FLAGS="-isystem $dev/include" -DCMAKE_CXX_FLAGS="-isystem $dev/include -Wno-class-memaccess" \
            -DCMAKE_EXE_LINKER_FLAGS="-L$lib/lib -static" -DBRULION_WERROR=ON
    fi
    nice cmake --build "$build" -j"${JOBS:-8}" ${1:+--target "$@"}
' _ "$build" "$mcf" "${targets[@]}"
if [[ -z $run ]]; then
    exit 0
fi
xvfb=$(nix build --no-link --print-out-paths nixpkgs#xorg.xvfb)/bin/Xvfb
display=
for n in $(seq 90 130); do
    if [[ ! -e /tmp/.X11-unix/X$n && ! -e /tmp/.X$n-lock ]]; then
        display=:$n
        break
    fi
done
"$xvfb" "$display" -screen 0 1600x1200x24 -nolisten tcp >/dev/null 2>&1 &
xpid=$!
trap 'wineserver -k 2>/dev/null; kill $xpid 2>/dev/null' EXIT
for _ in $(seq 50); do [[ -e /tmp/.X11-unix/X${display#:} ]] && break; sleep 0.1; done
# (A crash ends the program: no debugger waiting for someone.)
export DISPLAY=$display WINEPREFIX=${WINEPREFIX:-$HOME/.cache/brulion-wine} WINEDEBUG=${WINEDEBUG:--all} WINEDLLOVERRIDES=winedbg.exe=d
unset WAYLAND_DISPLAY
bash -c "$run"
