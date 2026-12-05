#!/usr/bin/env bash
# The winit host's platform services against a real display server, never on the screen of whoever
# runs it (tst_atrament_x11's and tst_atrament_wayland_sway's copyAndPaste and primarySelection):
# what the app writes to the clipboard and the primary selection another client reads (xclip on
# X11 under Xvfb; wl-paste on a headless sway — wlroots, a seat, both selection protocols), what
# another client writes the app reads; a URL handed to xdg-open (a fake one on PATH); a picture
# decoded by the host's decoder; the decorations (a server's on X11 and sway); on X11 files
# dragged in from another app (tests/x11dnd.rs).
# Run from anywhere: rust/crates/atrament-winit/check-services.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../../atrament"  # the atrament-rs workspace (docs/RUST.md P16)
out() { nix build "nixpkgs#$1^out" --no-link --print-out-paths 2>/dev/null | head -1; }
libs=""
for p in libx11 libxcursor libxrandr libxi libxcb libxkbcommon vulkan-loader wayland; do
    libs="$libs:$(out "$p")/lib"
done
export LD_LIBRARY_PATH="${libs#:}"
export VK_ICD_FILENAMES=${VK_ICD_FILENAMES:-/run/opengl-driver/share/vulkan/icd.d/lvp_icd.x86_64.json}
unset WAYLAND_DISPLAY DISPLAY
nix shell nixpkgs#cargo nixpkgs#rustc -c cargo build -q -p atrament-winit --example services
app=$PWD/target/debug/examples/services
work=$(mktemp -d /tmp/atr-svc.XXXXXX)
pids=()
cleanup() {
    for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
    rm -rf "$work"
}
trap cleanup EXIT
# A fake xdg-open: the URL it was given, into a file.
mkdir -p "$work/bin"
printf '#!/bin/sh\nprintf "%%s\\n" "$1" > "%s/opened"\n' "$work" >"$work/bin/xdg-open"
chmod +x "$work/bin/xdg-open"
picture=$here/../atrament-image/tests/data/png-translucent.png
fail=0
expect() { # name, wanted, got
    if [ "$2" == "$3" ]; then echo "  ok  $1: $3"; else echo "  FAIL $1: wanted '$2', got '$3'"; fail=1; fi
}
# Polls a command until it prints `wanted` (10 s).
until_prints() { # wanted, command…
    local wanted=$1 got=""
    shift
    for _ in $(seq 1 100); do
        got=$("$@" 2>/dev/null || true)
        [ "$got" == "$wanted" ] && break
        sleep 0.1
    done
    printf '%s' "$got"
}

echo "X11 (Xvfb, xclip):"
xvfb=$(out xorg-server)/bin/Xvfb
xclip=$(out xclip)/bin/xclip
# (A display number of its own, told once the server is ready.)
"$xvfb" -displayfd 5 -screen 0 1024x768x24 -nolisten tcp 5>"$work/display" >"$work/xvfb.log" 2>&1 &
pids+=($!)
for _ in $(seq 1 200); do [ -s "$work/display" ] && break; sleep 0.05; done
export DISPLAY=:$(cat "$work/display")
rm -f "$work/go" "$work/opened"
PATH="$work/bin:$PATH" ATRAMENT_DEBUG=1 "$app" --copy "skopiowane: zażółć" --select "zaznaczone: żółć" \
    --open "https://pl.wikipedia.org/wiki/Za%C5%BC%C3%B3%C5%82%C4%87" --decode "$picture" \
    --wait "$work/go" >"$work/x11.out" 2>"$work/x11.err" &
pids+=($!)
appx=$!
expect "the app's clipboard, read by xclip" "skopiowane: zażółć" \
    "$(until_prints "skopiowane: zażółć" "$xclip" -o -selection clipboard)"
expect "the app's primary selection, read by xclip" "zaznaczone: żółć" \
    "$(until_prints "zaznaczone: żółć" "$xclip" -o -selection primary)"
printf "%s" "gęślą jaźń" | "$xclip" -i -selection clipboard
printf '%s' "inne zaznaczenie" | "$xclip" -i -selection primary
touch "$work/go"
wait "$appx" || true
expect "xclip's clipboard, read by the app" "clipboard: gęślą jaźń" "$(grep '^clipboard:' "$work/x11.out")"
expect "xclip's primary selection, read by the app" "primary: inne zaznaczenie" "$(grep '^primary:' "$work/x11.out")"
expect "the clipboards" "clipboards: x11" "$(grep '^clipboards:' "$work/x11.err")"
expect "xdg-open" "https://pl.wikipedia.org/wiki/Za%C5%BC%C3%B3%C5%82%C4%87" "$(cat "$work/opened" 2>/dev/null)"
expect "decoded" "decoded: 33×21" "$(grep '^decoded:' "$work/x11.out")"
expect "decorations" "Server" "$(sed -n 's/^decorations: \([A-Za-z]*\),.*/\1/p' "$work/x11.out")"
# Files dragged in from another app (tests/x11dnd.rs: an XDND source of its own).
if ATRAMENT_DND_APP=$app nix shell nixpkgs#cargo nixpkgs#rustc -c \
    cargo test -q -p atrament-winit --test x11dnd >"$work/dnd.out" 2>&1; then
    echo "  ok  files dropped from another app (XDND): two, with their paths and URIs"
else
    echo "  FAIL files dropped from another app (XDND):"; tail -20 "$work/dnd.out"; fail=1
fi
unset DISPLAY

echo "Wayland (headless sway, wl-clipboard):"
sway=$(out sway)/bin/sway
wlc=$(out wl-clipboard)/bin
runtime=$work/run
mkdir -m 700 "$runtime"
printf 'output HEADLESS-1 resolution 1024x768 position 0 0\ndefault_border none\nfocus_follows_mouse no\n' >"$work/sway.conf"
env -u DISPLAY -u WAYLAND_DISPLAY -u SWAYSOCK XDG_RUNTIME_DIR="$runtime" WLR_BACKENDS=headless WLR_RENDERER=pixman \
    WLR_LIBINPUT_NO_DEVICES=1 "$sway" -c "$work/sway.conf" >"$work/sway.log" 2>&1 &
pids+=($!)
socket=""
for _ in $(seq 1 100); do
    socket=$(cd "$runtime" && ls wayland-* 2>/dev/null | grep -v lock | head -1 || true)
    [ -n "$socket" ] && [ -S "$runtime/$socket" ] && break
    sleep 0.05
done
[ -n "$socket" ] || { echo "sway did not start:"; cat "$work/sway.log"; exit 1; }
export XDG_RUNTIME_DIR=$runtime WAYLAND_DISPLAY=$socket
# The seat's keyboard (sway's headless seat has no device): a virtual keyboard (wtype) kept for
# the run — a selection is set with the serial of the keyboard's focus, and offered to the client
# that has it.
"$(out wtype)/bin/wtype" -k Shift_L -s 30000 -k Shift_L >/dev/null 2>&1 &
pids+=($!)
rm -f "$work/go" "$work/opened"
PATH="$work/bin:$PATH" ATRAMENT_DEBUG=1 "$app" --copy "skopiowane: zażółć" --select "zaznaczone: żółć" \
    --wait "$work/go" >"$work/wl.out" 2>"$work/wl.err" &
pids+=($!)
appw=$!
expect "the app's clipboard, read by wl-paste" "skopiowane: zażółć" \
    "$(until_prints "skopiowane: zażółć" "$wlc/wl-paste" --no-newline)"
expect "the app's primary selection, read by wl-paste" "zaznaczone: żółć" \
    "$(until_prints "zaznaczone: żółć" "$wlc/wl-paste" --primary --no-newline)"
"$wlc/wl-copy" "gęślą jaźń"
"$wlc/wl-copy" --primary "inne zaznaczenie"
touch "$work/go"
wait "$appw" || true
expect "wl-copy's clipboard, read by the app" "clipboard: gęślą jaźń" "$(grep '^clipboard:' "$work/wl.out")"
expect "wl-copy's primary selection, read by the app" "primary: inne zaznaczenie" "$(grep '^primary:' "$work/wl.out")"
expect "the clipboards" "clipboards: wayland" "$(grep '^clipboards:' "$work/wl.err")"
expect "decorations (sway draws them)" "Server" "$(sed -n 's/^decorations: \([A-Za-z]*\),.*/\1/p' "$work/wl.out")"
"$wlc/wl-copy" --clear 2>/dev/null || true
"$wlc/wl-copy" --primary --clear 2>/dev/null || true
unset WAYLAND_DISPLAY

echo "Wayland (headless weston: no server-side decorations):"
runtime2=$work/run2
mkdir -m 700 "$runtime2"
XDG_RUNTIME_DIR=$runtime2 "$(out weston)/bin/weston" --backend=headless --renderer=pixman \
    --socket=atrament --width=1024 --height=768 >"$work/weston.log" 2>&1 &
pids+=($!)
for _ in $(seq 1 100); do [ -S "$runtime2/atrament" ] && break; sleep 0.05; done
XDG_RUNTIME_DIR=$runtime2 WAYLAND_DISPLAY=atrament "$app" >"$work/weston.out" 2>&1 || true
expect "decorations (the app draws them)" "Client" "$(sed -n 's/^decorations: \([A-Za-z]*\),.*/\1/p' "$work/weston.out")"
if [ $fail -ne 0 ]; then
    for f in x11.out x11.err wl.out wl.err weston.out; do echo "--- $f"; cat "$work/$f"; done
    exit 1
fi
echo "all passed"
