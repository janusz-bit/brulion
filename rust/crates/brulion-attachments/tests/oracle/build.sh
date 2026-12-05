#!/usr/bin/env bash
# Builds the attachments oracle (oracle.cpp): run inside `nix develop` from the repository root.
#   rust/crates/brulion-attachments/tests/oracle/build.sh <build folder with brulion_core_attachments> <output>
set -euo pipefail
B=$1
OUT=$2
L=$B/src/core
clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
    $(pkg-config --cflags Qt6Core) -I src/core rust/crates/brulion-attachments/tests/oracle/oracle.cpp \
    "$L/attachments/libbrulion_core_attachments.a" "$L/index/libbrulion_core_index.a" \
    "$L/canvas/libbrulion_core_canvas.a" "$L/markdown/libbrulion_core_markdown.a" "$L/dates/libbrulion_core_dates.a" \
    "$L/text/libbrulion_core_text.a" "$L/util/libbrulion_core_util.a" "$B/3rdparty/miniz/libbrulion_miniz.a" \
    -o "$OUT" $(pkg-config --libs Qt6Core)
