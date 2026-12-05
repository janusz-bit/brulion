#!/usr/bin/env bash
# Builds the views oracle (oracle.cpp): run inside `nix develop` from the repository root.
#   rust/crates/brulion-views/tests/oracle/build.sh <build folder with brulion_core_views> <output>
set -euo pipefail
B=$1
OUT=$2
L=$B/src/core
clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
    $(pkg-config --cflags Qt6Core) -I src/core rust/crates/brulion-views/tests/oracle/oracle.cpp \
    "$L/views/libbrulion_core_views.a" "$L/dataview/libbrulion_core_dataview.a" \
    "$L/index/libbrulion_core_index.a" "$L/canvas/libbrulion_core_canvas.a" \
    "$L/markdown/libbrulion_core_markdown.a" "$L/dates/libbrulion_core_dates.a" \
    "$L/text/libbrulion_core_text.a" "$L/util/libbrulion_core_util.a" \
    -o "$OUT" $(pkg-config --libs Qt6Core)
