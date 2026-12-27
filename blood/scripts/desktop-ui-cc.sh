#!/usr/bin/env bash
set -euo pipefail

# Clang 19+ compiler wrapper for Blood `pkg/ui` Linux builds with wgpu-native v29.
# Blood clears CPATH/C_INCLUDE_PATH when compiling native packages; this wrapper
# passes `-DUI_LINUX_HAS_WGPU=1` plus the wgpu-native include/lib/rpath flags.

PREFIX="${WGPU_NATIVE_PREFIX:-$HOME/.local/wgpu-native}"
CC_BIN="${BRULION_CLANG:-}"
if [[ -z "$CC_BIN" ]]; then
  if command -v clang-19 >/dev/null 2>&1; then
    CC_BIN="clang-19"
  elif command -v clang-20 >/dev/null 2>&1; then
    CC_BIN="clang-20"
  else
    CC_BIN="clang"
  fi
fi

if [[ -d "$PREFIX/include/webgpu" && -d "$PREFIX/lib" ]]; then
  exec "$CC_BIN" -DUI_LINUX_HAS_WGPU=1 \
    -isystem "$PREFIX/include" \
    -L"$PREFIX/lib" \
    -Wl,-rpath,"$PREFIX/lib" \
    "$@"
else
  exec "$CC_BIN" "$@"
fi
