#!/usr/bin/env bash
# Builds the C++ oracle (oracle.cpp) against a build folder's canvas module and writes
# tests/qt_oracle.txt.gz with generate.py. Run inside `nix develop` from anywhere:
#   rust/crates/brulion-canvas/tests/oracle/run.sh <build folder, e.g. build-clang> <out folder> [dump folder]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../../.." && pwd)
build=$(cd "$1" && pwd)
out=$2
mkdir -p "$out"
libs=""
for m in canvas markdown dates text util; do
    libs="$libs $build/src/core/$m/libbrulion_core_$m.a"
done
# shellcheck disable=SC2046,SC2086
clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
    $(pkg-config --cflags Qt6Core) -I "$repo/src/core" "$here/oracle.cpp" $libs \
    -o "$out/oracle" $(pkg-config --libs Qt6Core)
python3 -I "$here/generate.py" "$out/oracle" ${3:+"$3"}
