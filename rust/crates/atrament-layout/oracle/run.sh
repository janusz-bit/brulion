#!/usr/bin/env bash
# The C++ layout's time on the benchmark the Rust example runs (oracle/bench.cpp), at -O2 from the
# framework's own sources (Qt-free). Run inside the flake's dev shell.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
build=${BUILD:-$(mktemp -d)}
clang++ -std=c++20 -O2 -DNDEBUG -I"$root/src/atrament" "$here/bench.cpp" "$root"/src/atrament/layout/*.cpp \
    "$root"/src/atrament/base/*.cpp -o "$build/atrament-layout-bench"
"$build/atrament-layout-bench"
