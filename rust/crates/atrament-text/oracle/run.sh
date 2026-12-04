#!/usr/bin/env bash
# The C++ text's lines and times on the corpus the Rust tests and example use (oracle/paragraphs.cpp),
# at -O2 from the framework's own sources and the vendored HarfBuzz. Run inside the flake's dev
# shell: nix develop -c rust/crates/atrament-text/oracle/run.sh [out dir]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
out=${1:-$here/../tests/data}
build=${BUILD:-$(mktemp -d)}
mkdir -p "$out" "$build"
if [ ! -f "$build/harfbuzz.o" ]; then
    clang++ -std=c++20 -O2 -DNDEBUG -w -fno-exceptions -fno-rtti -fno-threadsafe-statics \
        -I"$root/3rdparty/harfbuzz/src" -c "$root/3rdparty/harfbuzz/harfbuzz.cc" -o "$build/harfbuzz.o"
fi
clang++ -std=c++20 -O2 -DNDEBUG -I"$root/src/atrament" -I"$root/3rdparty/harfbuzz/src" "$here/paragraphs.cpp" \
    "$root"/src/atrament/text/*.cpp "$root"/src/atrament/base/*.cpp "$root"/src/atrament/scene/*.cpp \
    "$build/harfbuzz.o" -o "$build/atrament-text-oracle"
"$build/atrament-text-oracle" "$root" "$out"
