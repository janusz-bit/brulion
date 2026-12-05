#!/usr/bin/env bash
# Builds the reminders oracle (oracle.cpp): run inside `nix develop` from the repository root.
#   rust/crates/brulion-reminders/tests/oracle/build.sh <build folder with brulion_core_reminders> <output>
set -euo pipefail
B=$1
OUT=$2
L=$B/src/core
libs=()
for m in reminders index vault canvas markdown periodic fsrsfit log dates text util; do
    libs+=("$L/$m/libbrulion_core_$m.a")
done
clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
    $(pkg-config --cflags Qt6Core) -I src/core rust/crates/brulion-reminders/tests/oracle/oracle.cpp \
    "${libs[@]}" -o "$OUT" $(pkg-config --libs Qt6Core)
