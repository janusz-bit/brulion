#!/usr/bin/env bash
# The C++ oracle of atrament-rs's CPU renderer: compiles oracle/dump.cpp with the C++ framework's
# base, scene and raster sources (Qt-free; Qt only for gpucases.h's QtTest and the PNGs) at -O2,
# and writes the scenes and the C++ renderer's pixels into tests/goldens/ (the files the Rust tests
# compare with). Run inside the flake's dev shell: nix develop -c rust/crates/atrament-raster/oracle/run.sh
# Prints the C++ UI frame's time (tst_atrament_raster's uiFrameTime, at -O2).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
out=${1:-$here/../tests/goldens}
build=${BUILD:-$(mktemp -d)}
mkdir -p "$out"
srcs=()
for area in base scene raster; do
    for f in "$root"/src/atrament/$area/*.cpp; do srcs+=("$f"); done
done
# shellcheck disable=SC2046
clang++ -std=c++20 -O2 -fPIC -DNDEBUG -I"$root/src/atrament" -I"$root/tests/atrament" -I"$here" \
    $(pkg-config --cflags Qt6Test Qt6Gui) "$here/dump.cpp" "${srcs[@]}" \
    $(pkg-config --libs Qt6Test Qt6Gui) -o "$build/atrament-oracle-dump"
QT_QPA_PLATFORM=offscreen "$build/atrament-oracle-dump" "$out"
