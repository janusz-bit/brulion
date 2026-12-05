#!/usr/bin/env bash
# Builds the sync oracle (oracle.cpp): run inside `nix develop` from the repository root.
#   rust/crates/brulion-sync/tests/oracle/build.sh <build folder with brulion_core_sync> <output>
set -euo pipefail
B=$1
OUT=$2
L=$B/src/core
libs=()
for m in sync vault canvas drawing crypto markdown periodic fsrsfit dates log text util; do
    libs+=("$L/$m/libbrulion_core_$m.a")
done
libs+=("$B/3rdparty/bearssl/libbrulion_bearssl.a" "$B/3rdparty/miniz/libbrulion_miniz.a")
clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
    $(pkg-config --cflags Qt6Core Qt6Network) -I src/core -I src/core/sync rust/crates/brulion-sync/tests/oracle/oracle.cpp \
    "${libs[@]}" -o "$OUT" $(pkg-config --libs Qt6Core Qt6Network)
