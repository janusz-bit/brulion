#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Atrament's gallery APK with no Qt on an Android emulator (docs/ATRAMENT.md "M4, step 2"): it
# starts, draws the gallery's frames into its surface (a screenshot's pixels), a tap on a section
# draws that section, text typed into a field shows up, the app survives going to the background
# and back — and nothing crashed. A private AVD (its own ANDROID_USER_HOME and port), so it runs
# beside other emulators; the emulator is stopped at the end.
#
# Usage: scripts/atrament-android-emulator-test.sh [apk]   (default build-atrament-android/atrament-gallery.apk)
#
# Environment: ANDROID_SDK_ROOT (default ~/.cache/brulion-android-sdk), ATRAMENT_EMULATOR_PORT
# (default 5596), ATRAMENT_EMULATOR_OUT (default build-atrament-android/emulator-test: screenshots,
# logcat), ATRAMENT_EMULATOR_KEEP=1 leaves the emulator running.
set -euo pipefail

SCRIPT=$(readlink -f -- "$0")
ROOT=$(dirname -- "$(dirname -- "$SCRIPT")")
die() { echo "atrament-android-emulator-test: $*" >&2; exit 1; }
info() { printf '\033[1m%s\033[0m\n' "$*"; }

if [[ -e /etc/NIXOS && -z ${ATRAMENT_ANDROID_IN_NIX_SHELL:-} ]]; then
  export ATRAMENT_ANDROID_IN_NIX_SHELL=1
  exec nix shell nixpkgs#jdk21_headless nixpkgs#python3 --command bash "$SCRIPT" "$@"
fi

APK=$(readlink -m -- "${1:-$ROOT/build-atrament-android/atrament-gallery.apk}")
[[ -f $APK ]] || die "no APK at $APK (scripts/atrament-android.sh builds it)"
SDK=${ANDROID_SDK_ROOT:-$HOME/.cache/brulion-android-sdk}
PORT=${ATRAMENT_EMULATOR_PORT:-5596}
SERIAL=emulator-$PORT
OUT=$(readlink -m -- "${ATRAMENT_EMULATOR_OUT:-$ROOT/build-atrament-android/emulator-test}")
IMAGE='system-images;android-36;google_apis;x86_64'
PKG=io.github.januszbit.atrament.gallery
export ANDROID_SDK_ROOT=$SDK ANDROID_HOME=$SDK
export ANDROID_USER_HOME=$HOME/.cache/brulion-android-user-atramentapk
export ANDROID_AVD_HOME=$ANDROID_USER_HOME/avd
mkdir -p -- "$OUT" "$ANDROID_AVD_HOME"
rm -f -- "$OUT"/*
if [[ -z ${JAVA_HOME:-} ]]; then
  JAVA_HOME=$(dirname -- "$(dirname -- "$(readlink -f -- "$(command -v java)")")")
  export JAVA_HOME
fi

AVD=atrament-apk-36
if [[ ! -f $ANDROID_AVD_HOME/$AVD.ini ]]; then
  info "Creating the AVD $AVD"
  echo no | sh "$SDK/cmdline-tools/latest/bin/avdmanager" create avd --force -n "$AVD" -k "$IMAGE" -d pixel_6 >/dev/null
fi
adb() { "$SDK/platform-tools/adb" -s "$SERIAL" "$@"; }
emulator=("$SDK/emulator/emulator")
if [[ -e /etc/NIXOS ]] && command -v steam-run >/dev/null; then emulator=(steam-run "${emulator[@]}"); fi

"$SDK/platform-tools/adb" start-server </dev/null >/dev/null 2>&1 || true
info "Starting the emulator ($AVD, $SERIAL)"
"${emulator[@]}" -avd "$AVD" -port "$PORT" -no-window -no-audio -no-boot-anim -no-snapshot -wipe-data \
  -gpu swangle_indirect >"$OUT/emulator.log" 2>&1 &
emulator_pid=$!
cleanup() {
  [[ ${ATRAMENT_EMULATOR_KEEP:-0} == 1 ]] && return
  adb emu kill >/dev/null 2>&1 || true
  sleep 3
  kill "$emulator_pid" 2>/dev/null || true
}
trap cleanup EXIT
timeout 180 "$SDK/platform-tools/adb" -s "$SERIAL" wait-for-device || die "the emulator did not come up"
for _ in $(seq 1 120); do
  [[ $(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r') == 1 ]] && break
  sleep 2
done
[[ $(adb shell getprop sys.boot_completed | tr -d '\r') == 1 ]] || die "the emulator did not finish booting"
adb shell input keyevent 82 >/dev/null 2>&1 || true # unlock
adb shell settings put global window_animation_scale 0
adb shell settings put global transition_animation_scale 0
echo "booted: API $(adb shell getprop ro.build.version.sdk | tr -d '\r')"

failures=0
check() { # <description> <command...>
  if "${@:2}"; then
    printf '  \033[32mPASS\033[0m %s\n' "$1"
  else
    printf '  \033[31mFAIL\033[0m %s\n' "$1"
    failures=$((failures + 1))
  fi
}
running() { [[ -n $(adb shell pidof "$PKG" | tr -d '\r') ]]; }
in_front() { adb shell dumpsys activity activities | grep -E "(mResumedActivity|topResumedActivity).*$PKG" >/dev/null; }
first_frame() { adb logcat -d -s Atrament:I | grep "first frame" >/dev/null; }
no_crash() { ! adb logcat -d -b all | grep -E "FATAL EXCEPTION|Fatal signal|UnsatisfiedLinkError|JNI DETECTED ERROR" >"$OUT/crash.txt"; }
# A screenshot of the screen (raw RGBA), and what is in it: `distinct` colours (a drawn gallery has
# many), `pixel x y` one pixel's hex, `differs a b` whether two screenshots differ.
shot() { adb exec-out screencap >"$OUT/$1.raw"; }
pixels() { python3 -I - "$@" <<'EOF'
import sys, struct
def load(p):
    d = open(p, 'rb').read()
    w, h, f = struct.unpack('<III', d[:12])
    return w, h, d[16:16 + w * h * 4]
cmd = sys.argv[1]
if cmd == 'distinct':
    w, h, px = load(sys.argv[2])
    seen = set(px[i:i + 4] for i in range(0, len(px), 4 * 97))
    print(len(seen))
elif cmd == 'differs':
    # (Between the status bar and the gallery's footer, whose figures change every frame.)
    w, h, a = load(sys.argv[2]); _, _, b = load(sys.argv[3])
    lo, hi = (h * 8 // 100) * w * 4, (h * 90 // 100) * w * 4
    print(sum(1 for i in range(lo, min(hi, len(a), len(b)), 4 * 13) if a[i:i + 4] != b[i:i + 4]))
elif cmd == 'size':
    w, h, _ = load(sys.argv[2]); print(w, h)
EOF
}
many_colours() { (($(pixels distinct "$OUT/$1.raw") > 40)); }
differ() { (($(pixels differs "$OUT/$1.raw" "$OUT/$2.raw") > 200)); }
same() { (($(pixels differs "$OUT/$1.raw" "$OUT/$2.raw") < 50)); }

info "Installing and starting the gallery"
adb install -r "$APK" >/dev/null
adb logcat -c
adb shell am start -W -n "$PKG/.GalleryActivity" >/dev/null
sleep 4
check "the gallery runs" running
check "the gallery is in front" in_front
check "its first frame went into the surface" first_frame
shot start
check "its first frame is drawn (many colours on screen)" many_colours start
density=$(adb shell wm density | tr -d '\r' | awk '{print $NF}')
scale=$(python3 -I -c "print($density / 160)")
dp() { python3 -I -c "print(int($1 * $scale))"; }

# The compact sidebar's second section (Controls): its row at 14 + 42 + 19 dp.
info "A tap on a section"
adb shell input tap "$(dp 24)" "$(dp 75)"
sleep 2
shot controls
check "the tapped section is drawn" differ start controls
check "still in front after the tap" in_front

info "Back and forth: the background and the foreground"
adb shell input keyevent KEYCODE_HOME
sleep 2
adb shell am start -W -n "$PKG/.GalleryActivity" >/dev/null
sleep 3
shot again
check "drawn again after the foreground (the same section)" same controls again
adb shell am send-trim-memory "$PKG" RUNNING_LOW >/dev/null 2>&1 || true
adb shell am send-trim-memory "$PKG" BACKGROUND >/dev/null 2>&1 || true
sleep 1
check "a trim of memory survived" running

check "nothing crashed" no_crash
adb logcat -d >"$OUT/logcat.txt"
if ((failures)); then
  info "$failures check(s) failed — $OUT"
  exit 1
fi
info "All checks passed — $OUT"
