#!/usr/bin/env bash
# Runs a command inside a headless sway (wlroots) on the Intel GPU at 1280 × 800 (sway.conf):
# the compositor of docs/GPUI-EVALUATION.md's runs. GPUI needs a wl_seat, which weston's headless
# backend lacks; sway's headless backend has one.
#
#   SWAY=/nix/store/…/bin/sway bench/with-sway.sh <command…>
# Environment: SWAY (default: sway on PATH), GPU_RENDER_NODE (default: the Intel iGPU's render
# node /dev/dri/by-path/pci-0000:00:02.0-render), EVAL_RUNTIME (a short directory for the socket).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sway="${SWAY:-$(command -v sway)}"
node="${GPU_RENDER_NODE:-/dev/dri/by-path/pci-0000:00:02.0-render}"
rt="${EVAL_RUNTIME:-/tmp/gpuieval-$$}"
mkdir -p "$rt" && chmod 700 "$rt"
mesa=/run/opengl-driver/share/glvnd/egl_vendor.d/50_mesa.json
env -i HOME="$HOME" PATH=/run/current-system/sw/bin XDG_RUNTIME_DIR="$rt" WLR_BACKENDS=headless \
  WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=gles2 WLR_RENDER_DRM_DEVICE="$(readlink -f "$node")" \
  __EGL_VENDOR_LIBRARY_FILENAMES="$mesa" "$sway" -c "$here/sway.conf" >"$rt/sway.log" 2>&1 &
sway_pid=$!
# (The launcher's pid is not sway's when a wrapper forks: sway's own comes from its IPC socket.)
real_pid=""
stop() {
  kill $sway_pid $real_pid 2>/dev/null || true
  wait $sway_pid 2>/dev/null || true
  for _ in $(seq 50); do [[ -n "$real_pid" && -e /proc/$real_pid ]] || break; sleep 0.05; done
  [[ -n "$real_pid" && -e /proc/$real_pid ]] && kill -9 $real_pid 2>/dev/null
  rm -rf "$rt"
}
trap stop EXIT
for _ in $(seq 100); do
  sock=$(ls "$rt" 2>/dev/null | grep -m1 '^wayland-[0-9]*$' || true)
  [[ -n "$sock" ]] && break
  sleep 0.05
done
[[ -n "$sock" ]] || { cat "$rt/sway.log" >&2; exit 3; }
for _ in $(seq 100); do
  ipc=$(ls "$rt"/sway-ipc.*.sock 2>/dev/null | head -1 || true)
  [[ -n "$ipc" ]] && break
  sleep 0.05
done
real_pid=$(basename "$ipc" .sock | awk -F. '{print $NF}')
env -u DISPLAY XDG_RUNTIME_DIR="$rt" WAYLAND_DISPLAY="$sock" SWAYSOCK="$ipc" \
  __EGL_VENDOR_LIBRARY_FILENAMES="$mesa" "$@"
