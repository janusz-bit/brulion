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
# (default 5576: adb finds emulators on 5554–5585 by itself), ATRAMENT_EMULATOR_OUT (default build-atrament-android/emulator-test: screenshots,
# logcat), ATRAMENT_EMULATOR_RENDERER=gpu asks for the GPU renderer, ATRAMENT_M4_APP_APK=<apk>
# checks M4's gate on Brulion itself (ATRAMENT_M4_GATE=enforce: a failure, else expected), ATRAMENT_EMULATOR_KEEP=1 keeps the emulator until build-atrament-android/emulator-test/keep is removed.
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
PORT=${ATRAMENT_EMULATOR_PORT:-5576}
SERIAL=emulator-$PORT
OUT=$(readlink -m -- "${ATRAMENT_EMULATOR_OUT:-$ROOT/build-atrament-android/emulator-test}")
IMAGE='system-images;android-36;google_apis;x86_64'
PKG=io.github.januszbit.atrament.gallery
export ANDROID_SDK_ROOT=$SDK ANDROID_HOME=$SDK
# (Not the AVD of this script's first copies, on port 5578 without a lock: they would wipe it.)
export ANDROID_USER_HOME=$HOME/.cache/brulion-android-user-atrament-android
export ANDROID_AVD_HOME=$ANDROID_USER_HOME/avd
mkdir -p -- "$OUT" "$ANDROID_AVD_HOME"
# One run at a time on this AVD and port: a second one (another worktree's copy of this script)
# would wipe this one's emulator and kill it when it ends. It waits here instead.
exec 9>"$ANDROID_USER_HOME/atrament-emulator.lock"
if ! flock -n 9; then
  info "Another run has the emulator on port $PORT: waiting for it"
  flock 9
fi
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
  [[ -z ${logcat_pid:-} ]] || kill "$logcat_pid" 2>/dev/null || true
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
running() { [[ -n $(adb shell pidof "${1:-$PKG}" | tr -d '\r') ]]; }
adb_log_has() { adb logcat -d -s AtramentIme:D | grep -F -- "$1" >/dev/null; }
not_running() { ! running "$@"; }
# Home, then `am kill` until the package's process is gone (it ends only a process Android sees as
# idle in the background).
kill_in_background() { # <package>
  adb shell input keyevent KEYCODE_HOME
  sleep 2
  for _ in 1 2 3 4 5; do
    adb shell am kill "$1"
    sleep 2
    not_running "$1" && break
  done
}
in_front() { adb shell dumpsys activity activities | grep -E "(mResumedActivity|topResumedActivity).*$PKG" >/dev/null; }
first_frame() { adb logcat -d -s Atrament:I | grep "first frame" >/dev/null; }
no_crash() { ! adb logcat -d -b all | grep -E "FATAL EXCEPTION|Fatal signal|UnsatisfiedLinkError|JNI DETECTED ERROR" >"$OUT/crash.txt"; }
# A screenshot of the screen (raw RGBA), and what is in it: `distinct` colours (a drawn gallery has
# many), `pixel x y` one pixel's hex, `differs a b` whether two screenshots differ.
shot() { # (a busy emulator gives an empty capture now and then: tried again)
  local _
  for _ in 1 2 3 4 5; do
    adb exec-out screencap >"$OUT/$1.raw" || true
    (($(stat -c %s "$OUT/$1.raw") > 1024)) && return 0
    sleep 1
  done
}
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
elif cmd == 'content-differs':
    # (As differs, without the right edge's scroll bar — its thumb follows the list's estimated
    # height, which a fresh start has not measured yet — and the best of the second moved up to two
    # device pixels up or down: a place kept in logical pixels lands within one.)
    w, h, a = load(sys.argv[2]); _, _, b = load(sys.argv[3])
    edge = w * 94 // 100
    def at(px, x, y): return px[(y * w + x) * 4:(y * w + x) * 4 + 4]
    print(min(sum(1 for y in range(h * 10 // 100, h * 88 // 100, 7) for x in range(0, edge, 13)
                  if at(a, x, y) != at(b, x, y + dy)) for dy in range(-2, 3)))
elif cmd == 'size':
    w, h, _ = load(sys.argv[2]); print(w, h)
EOF
}
many_colours() { (($(pixels distinct "$OUT/$1.raw") > 40)); }
differ() { (($(pixels differs "$OUT/$1.raw" "$OUT/$2.raw") > 200)); }
same() { (($(pixels differs "$OUT/$1.raw" "$OUT/$2.raw") < 50)); }
# (Its threshold: a place restored to a fraction of a pixel draws its glyphs a little differently —
# about 200 samples on the emulator; three pixels off is 850 and more, another place thousands.)
same_content() { (($(pixels content-differs "$OUT/$1.raw" "$OUT/$2.raw") < 400)); }

# The log as it comes (kept even when the emulator ends early): logcat-live.txt.
"$SDK/platform-tools/adb" -s "$SERIAL" logcat -v time >"$OUT/logcat-live.txt" 2>/dev/null &
logcat_pid=$!

info "Installing and starting the gallery"
adb install -r "$APK" >/dev/null
# ATRAMENT_EMULATOR_RENDERER=gpu: the GPU renderer (gpu/gpupresenter.h) asked for.
if [[ ${ATRAMENT_EMULATOR_RENDERER:-cpu} == gpu ]]; then
  adb shell setprop debug.atrament.renderer gpu
fi
# ATRAMENT_EMULATOR_WEBGPU_BACKEND=gl|vulkan: the GPU renderer's backend (gl needs wgpu-native
# built with OpenGL ES: BRULION_WGPU_BACKENDS=vulkan,gles scripts/wgpu-native-android.sh).
if [[ -n ${ATRAMENT_EMULATOR_WEBGPU_BACKEND:-} ]]; then
  adb shell setprop debug.atrament.webgpu.backend "$ATRAMENT_EMULATOR_WEBGPU_BACKEND"
fi
adb logcat -c
adb shell am start -W -n "$PKG/.GalleryActivity" >/dev/null
sleep 4
check "the gallery runs" running
check "the gallery is in front" in_front
check "its first frame went into the surface" first_frame
gpu_frame() { adb logcat -d -s Atrament:I | grep "first frame.*(GPU)" >/dev/null; }
if [[ ${ATRAMENT_EMULATOR_RENDERER:-cpu} == gpu ]]; then
  check "... drawn by the GPU renderer (WebGPU on Vulkan)" gpu_frame
fi
shot start
check "its first frame is drawn (many colours on screen)" many_colours start
density=$(adb shell wm density | tr -d '\r' | awk '{print $NF}')
scale=$(python3 -I -c "print($density / 160)")
# Where the view is on screen (its last surface; below the status bar: the safe area).
view_at() { adb logcat -d -s Atrament:I | grep -o 'surface [0-9x]* px at [0-9]*,[0-9]*' | tail -n1 | sed 's/.* at //'; }
# A point of the view in dp as the screen's px: `x y`.
at() { local o; o=$(view_at); python3 -I -c "print(int(${o%,*} + $1 * $scale), int(${o#*,} + $2 * $scale))"; }
dp() { python3 -I -c "print(int($1 * $scale), int($2 * $scale))"; } # (a point on the screen, in dp)
inset_top() { local y; y=$(view_at | cut -d, -f2); [[ -n $y ]] && ((y > 0)); }

# The compact sidebar's second section (Controls): its row at 14 + 42 + 19 dp.
info "A tap on a section"
check "the view sits below the status bar (the window's insets)" inset_top
# shellcheck disable=SC2046 # (x and y)
adb shell input tap $(at 24 75)
sleep 2
shot controls
check "the tapped section is drawn" differ start controls
check "still in front after the tap" in_front

info "The semantic tree as virtual views (UI Automator reads them as TalkBack does)"
# The first dump turns accessibility on (the tree is built from the next frame), the second reads it.
dump() { adb shell uiautomator dump /sdcard/atrament.xml >/dev/null 2>&1; adb shell cat /sdcard/atrament.xml >"$OUT/tree.xml"; }
dump
sleep 2
dump
in_tree() { grep -o "<node [^>]*$1[^>]*" "$OUT/tree.xml" >/dev/null; }
check "the heading Kontrolki" in_tree 'text="Kontrolki" [^>]*class="android.widget.TextView"'
check "the button Zapisz, clickable" in_tree 'text="Zapisz" [^>]*class="android.widget.Button"[^>]*clickable="true"'
check "the switch, checkable and checked" in_tree 'class="android.widget.Switch"[^>]*checkable="true" checked="true"'
check "the slider" in_tree 'class="android.widget.SeekBar"'
check "the note's text in an EditText" in_tree 'text="Jutro o 9 zadzwonić do Łucji.'
# shellcheck disable=SC2016 # (a regular expression: \$ is a dollar)
check "a tab's place among its tabs (tab 2 of 4)" in_tree 'class="android.app.ActionBar\$Tab"'
# Material's minimum interactive size (Platform::minimumHitSize: 48 dp): the button Zapisz is
# drawn 36 dp tall, its bounds for TalkBack at least 48 dp (126 px at 2.625).
tall_enough() {
  python3 -I - "$OUT/tree.xml" "$(python3 -I -c "print(48 * $scale)")" <<'PY'
import re, sys
t = open(sys.argv[1]).read()
m = re.search(r'text="Zapisz" [^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', t)
sys.exit(0 if m and int(m[4]) - int(m[2]) >= float(sys.argv[2]) - 1 else 1)
PY
}
check "the button Zapisz takes presses within 48 dp (its bounds)" tall_enough
check "bounds on the screen, below the status bar" in_tree 'text="Zapisz" [^>]*bounds="\[[0-9]*,[1-9][0-9]*\]'

info "Back (predictive back: no KEYCODE_BACK for an app targeting Android 16)"
adb shell input keyevent KEYCODE_BACK
sleep 2
not_in_front() { ! in_front; }
check "Back with nothing to close sends the gallery to the background" not_in_front
check "... alive, not finished" running
adb shell am start -W -n "$PKG/.GalleryActivity" >/dev/null
sleep 3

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

info "The platform's image decoder (Platform::decodeImage: Android's ImageDecoder, on a worker thread)"
adb shell am broadcast -a io.github.januszbit.atrament.gallery.IME -p "$PKG" --es steps decode >/dev/null
sleep 1
decoded() { adb logcat -d -s AtramentIme:I | grep -F "decoded=$1" >/dev/null; }
# (A PNG of 300 × 200 to at most 100 px: 100 × 67; its first pixel red, opaque.)
check "a PNG decoded to its longer side's limit, its pixels RGBA" decoded "100x67 255,0,0,255"

info "The looper as Qt's dispatcher rides it (qtloop/loophost.h: a watched fd, a timer, waits in it)"
adb shell am broadcast -a io.github.januszbit.atrament.gallery.IME -p "$PKG" --es steps loop >/dev/null
sleep 1
looped() { adb logcat -d -s AtramentIme:I | grep -F "loop $1" >/dev/null; }
check "a pipe's bytes read and a timer fired in the looper's waits, nothing after unwatch" looped "read=pętla timer=1 unwatched=0"

info "The platform's media player (Platform::openMedia / probeMedia: Android's MediaPlayer)"
adb shell am broadcast -a io.github.januszbit.atrament.gallery.IME -p "$PKG" --es steps media >/dev/null
sleep 4
media_log() { adb logcat -d -s Atrament:I | grep -E "media (state|probed)" >"$OUT/media.txt" || true; grep -E -- "$1" "$OUT/media.txt" >/dev/null; }
check "a WAV's card from the probe: about a second, no picture" media_log "media probed (9[0-9]{2}|10[0-9]{2}) video 0"
check "the player gets ready (state 1)" media_log "media state 1 at"
check "... plays (state 2)" media_log "media state 2 at"
check "... and ends (state 5) after its second" media_log "media state 5 at (9[0-9]{2}|1[0-9]{3})"

info "The system's file picker (Platform::pickFiles: the Storage Access Framework)"
documents_in_front() { adb shell dumpsys activity activities | grep -E "(mResumedActivity|topResumedActivity).*documentsui" >/dev/null; }
picked() { adb logcat -d -s Atrament:I | grep -F "picked=$1" >/dev/null; }
for kind in 2 0; do # (a folder, then a file)
  adb shell am broadcast -a io.github.januszbit.atrament.gallery.IME -p "$PKG" --es steps "pick:$kind" >/dev/null
  sleep 3
  check "the picker (kind $kind) is the system's DocumentsUI" documents_in_front
  adb shell input keyevent KEYCODE_BACK
  sleep 2
done
check "cancelled pickers answer with nothing chosen" picked "0 "
check "... and the gallery is in front again" in_front

info "The system's look and motion reach the window (Appearance)"
appearance_has() { adb logcat -d -s Atrament:I | grep "appearance: $1" >/dev/null; }
adb shell settings put system font_scale 1.3
adb shell settings put global animator_duration_scale 0
sleep 3
check "the system's font size (text scale 1.30)" appearance_has "dark ., reduced motion ., text scale 1.30"
check "animations off (reduced motion)" appearance_has "dark ., reduced motion 1"
adb shell settings put system font_scale 1.0
adb shell settings put global animator_duration_scale 1
sleep 2

info "The process ended in the background, then started again (its saved state)"
kill_in_background "$PKG"
check "the process ended in the background" not_running
adb shell am start -W -n "$PKG/.GalleryActivity" >/dev/null
sleep 4
shot restored
check "back as it was: the same section, from its saved state" same controls restored

info "The input method's calls on a field (AtramentInputConnection, JNI, the field)"
echo "  input methods: $(adb shell ime list -s | tr -d '\r' | tr '\n' ' ')"
# The note field of Controls (multiline: purpose 5), focused by a tap.
# shellcheck disable=SC2046 # (x and y)
adb shell input tap $(at 229 686)
sleep 2
# probe [steps]: the input method's calls through the gallery's ImeProbe (one batch edit), then
# the field's state.
probe() {
  adb shell am broadcast -a io.github.januszbit.atrament.gallery.IME -p "$PKG" --es steps "'${1:-}'" >/dev/null
  sleep 0.7
  adb logcat -d -s AtramentIme:I | grep 'field=' | tail -n1
}
has() { grep -F -- "$2" <<<"$1" >/dev/null; }
state=$(probe)
check "a tap on the note focuses it for the input method ($state)" has "$state" "field=5 text=[Jutro o 9 zadzwonić do Łucji."
# Gboard's word: letters composed, the word and its space committed.
state=$(probe "select:0:0;composing:z;composing:zaż;composing:zażółć;commit:zażółć :1")
check "a word composed and committed, the caret after its space ($state)" has "$state" "text=[zażółć Jutro o 9 zadzwonić do Łucji.⏎Kupić: chleb, masło, żurek.] sel=7,7 before=[łć ] after=[Jut]"
# Backspace into the word: the space deleted, the word taken back into a composition, changed.
state=$(probe "delete:1:0;region:0:6;composing:gęś")
check "a word taken back into a composition and changed ($state)" has "$state" "text=[gęśJutro o 9 zadzwonić do Łucji.⏎Kupić" 
check "... the caret where it was ($state)" has "$state" "sel=3,3 before=[gęś] after=[Jut]"
state=$(probe "finish;delete:3:1;commit:J:1")
check "deleted around the caret, a letter committed ($state)" has "$state" "text=[Jutro o 9 zadzwonić do Łucji.⏎Kupić: chleb, masło, żurek.] sel=1,1"
# Gboard's own keys, tapped where its window shows them (UI Automator's dump of every window): a
# misspelled word and the space after it, at the text's end — Gboard corrects it there through
# deleteSurroundingText, commitCorrection and commitText in one batch, as in Android's EditText;
# the emulator's Gboard commits letter by letter, composing nothing, in EditText too.
gboard_keys() { # (a failed dump leaves no keys to find: the check below fails, the run goes on)
  adb shell uiautomator dump --windows /sdcard/keys.xml >/dev/null 2>&1 || true
  adb shell cat /sdcard/keys.xml >"$OUT/keys.xml" 2>/dev/null || true
}
key_at() { python3 -I - "$OUT/keys.xml" "$1" <<'PY'
import re, sys
t = open(sys.argv[1]).read()
m = re.search(r'content-desc="%s"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"' % re.escape(sys.argv[2]), t, re.I)  # (Shift on: Gboard names its keys in capitals)
print((int(m[1]) + int(m[3])) // 2, (int(m[2]) + int(m[4])) // 2) if m else print("")
PY
}
type_on_gboard() { # <keys…> (content descriptions: t, e, Space…)
  local k xy
  for k in "$@"; do
    xy=$(key_at "$k")
    [[ -n $xy ]] || return 1
    # shellcheck disable=SC2086 # (x and y)
    adb shell input tap $xy
    sleep 0.8
  done
}
probe "select:9999:9999;commit: :1" >/dev/null
sleep 1
for _ in 1 2 3; do # (a dump of every window now and then leaves the keyboard's out)
  gboard_keys
  [[ -n $(key_at t) ]] && break
  sleep 2
done
if type_on_gboard t e h Space; then
  sleep 1.5
  state=$(probe)
  # (Its autocorrection — "teh" → "The " — is Gboard's choice: right after a fresh boot it may
  # leave the word; it does the same in Android's EditText, checked by hand: docs/ATRAMENT.md.)
  check "Gboard's keys: a word typed at the text's end, capitalised after the full stop ($state)" \
    grep -E -- "żurek\. (Teh|The) \] sel=62,62" <<<"$state"
else
  check "Gboard's keys found in its window" false
fi
told() { adb logcat -d -s AtramentIme:D | grep -F "updateSelection $1" >/dev/null; }
check "InputMethodManager told the selection after a batch" told "7,7 composing -1,-1"
check "... and a composition's region" told "3,3 composing 0,3"
check "the input method was restarted for the field (fieldChanged 5)" adb_log_has "fieldChanged 5"

info "M4's gate on Android: what the process loaded (no QtGui, no QtQuick)"
# The libraries a running process mapped (the emulator's userdebug image: su reads its maps).
# The shared libraries a package's process mapped: by their names, and — stored uncompressed in the
# APK (extractNativeLibs=false), mapped from base.apk — by the APK's entry at the mapping's offset.
loaded_libs() { # <package> <its APK>
  local pid
  pid=$(adb shell pidof "$1" | tr -d '\r')
  [[ -n $pid ]] || return 1
  adb shell su 0 cat "/proc/$pid/maps" >"$OUT/maps-$1.txt"
  python3 -I - "$2" "$OUT/maps-$1.txt" <<'PY'
import sys, zipfile
entries = []
with open(sys.argv[1], 'rb') as f:
    for i in zipfile.ZipFile(sys.argv[1]).infolist():
        f.seek(i.header_offset + 26)
        n, x = int.from_bytes(f.read(2), 'little'), int.from_bytes(f.read(2), 'little')
        start = i.header_offset + 30 + n + x
        entries.append((start, start + i.compress_size, i.filename.rsplit('/', 1)[-1]))
names = set()
for line in open(sys.argv[2]):
    parts = line.split()
    if len(parts) < 6:
        continue
    if parts[5].endswith('.so'):
        names.add(parts[5].rsplit('/', 1)[-1])
    elif parts[5].endswith('/base.apk'):
        offset = int(parts[2], 16)
        names.update(n for a, b, n in entries if a <= offset < b and n.endswith('.so'))
print('\n'.join(sorted(names)))
PY
}
adb shell am start -W -n "$PKG/.GalleryActivity" >/dev/null
sleep 2
loaded_libs "$PKG" "$APK" >"$OUT/gallery-libs.txt" || true
# (Its own library among them: the APK's libraries are seen at all.)
no_qt_loaded() { grep -q -x libatramentgallery.so "$OUT/gallery-libs.txt" && ! grep -q -i 'qt' "$OUT/gallery-libs.txt"; }
check "the gallery's process loaded no Qt library ($(grep -c . "$OUT/gallery-libs.txt") libraries)" no_qt_loaded
# ATRAMENT_M4_APP_APK=<Brulion's x86_64 APK> (scripts/atrament-android-app.sh: the app's entry on
# this platform, src/app/entry/android): the app itself — it opens its notebook and draws, and M4's
# gate. Until its C++ leaves QtGui (as on Linux: tst_atrament_m4gate) it loads QtGui: an expected
# failure, reported and not counted, unless ATRAMENT_M4_GATE=enforce.
if [[ -n ${ATRAMENT_M4_APP_APK:-} ]]; then
  aapt2=$(find "$SDK/build-tools" -name aapt2 | sort | tail -n1)
  APP_PKG=$("$aapt2" dump packagename "$ATRAMENT_M4_APP_APK" 2>/dev/null || true)
  adb install -r "$ATRAMENT_M4_APP_APK" >/dev/null
  # Its notebook (the app's files: a debuggable APK's, through run-as): ten days of the journal
  # before today, each a few blocks — something to scroll.
  adb shell run-as "$APP_PKG" mkdir -p files/notebook/journals
  for d in $(seq 1 10); do
    day=$(date -d "-$d day" +%F)
    printf -- '- Dzień %s: zakupy — chleb, masło, żurek\n- Zadzwonić do Łucji o %d\n- Notatka źdźbło %d\n' "$day" "$d" "$d" |
      adb shell run-as "$APP_PKG" sh -c "'cat > files/notebook/journals/$day.md'"
  done
  # (Polish for the app alone — Android 13's per-app language: the translations and the locale.)
  adb shell cmd locale set-app-locales "$APP_PKG" --locales pl-PL >/dev/null 2>&1 || true
  adb shell monkey -p "$APP_PKG" -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1
  sleep 15
  app_started() { adb logcat -d -s Brulion:I | grep -F "started: " >/dev/null; }
  check "the app ($APP_PKG) opened its notebook" app_started
  shot app
  check "the app draws its window" many_colours app
  # Its words: a phone's (tap, not click), in the app's language (its QTranslator, the .qm files).
  adb shell uiautomator dump /sdcard/brulion.xml >/dev/null 2>&1
  adb shell cat /sdcard/brulion.xml >"$OUT/app-tree.xml"
  app_says() { grep -F -- "$1" "$OUT/app-tree.xml" >/dev/null; }
  check "the app's journal speaks Polish to a finger (Stuknij, aby zacząć pisać)" app_says "Stuknij, aby zacząć pisać"
  # Its journal scrolled to earlier days, the process ended in the background, started again: the
  # same days at the same place (openApp's savedState: the day and its offset).
  # shellcheck disable=SC2046 # (two coordinates each)
  # (Slowly, no fling: the same place each run — into the first block of yesterday, under its date.)
  adb shell input swipe $(dp 180 600) $(dp 180 225) 2500 # (a finger up the screen: earlier days, below)
  sleep 2
  shot app-scrolled
  kill_in_background "$APP_PKG"
  check "the app's process ended in the background" not_running "$APP_PKG"
  # (Back through the launcher's intent, as it started: its task, so Android hands the activity
  # its saved state — an explicit `am start -n` would be another task's fresh start.)
  adb shell monkey -p "$APP_PKG" -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1
  sleep 6
  shot app-restored
  check "the app scrolled (earlier days shown)" differ app app-scrolled
  check "the app back as it was: the same days, from its saved state" same_content app-scrolled app-restored
  # Writing in it (after its place's check: the keyboard it opens stays on the screen): a tap on
  # today's prompt (where its accessibility node is), then text from the
  # input method's side (AtramentInputConnection's commitText through JNI; with R8 on, a class the
  # native side reaches but R8 left out shows here, at run time).
  # (Back to today, at the stream's top, and the tree read again: where its prompt is now.)
  # shellcheck disable=SC2046 # (two coordinates each)
  adb shell input swipe $(dp 180 200) $(dp 180 700) 300
  sleep 1
  # shellcheck disable=SC2046
  adb shell input swipe $(dp 180 200) $(dp 180 700) 300
  sleep 2
  adb shell uiautomator dump /sdcard/brulion.xml >/dev/null 2>&1
  adb shell cat /sdcard/brulion.xml >"$OUT/app-tree-top.xml"
  prompt=$(grep -o 'text="[^"]*Stuknij[^"]*"[^>]*bounds="\[[0-9]*,[0-9]*\]\[[0-9]*,[0-9]*\]"' "$OUT/app-tree-top.xml" |
    sed -nE 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/p' | head -n1)
  if [[ -n $prompt ]]; then
    read -r x0 y0 x1 y1 <<<"$prompt"
    adb shell input tap $(((x0 + x1) / 2)) $(((y0 + y1) / 2))
    sleep 2
    adb shell input text "Kupic%schleb%si%smaslo"
    sleep 2
    adb shell uiautomator dump /sdcard/brulion.xml >/dev/null 2>&1
    adb shell cat /sdcard/brulion.xml >"$OUT/app-tree-typed.xml"
  fi
  app_typed() { grep -F -- "Kupic chleb i maslo" "$OUT/app-tree-typed.xml" >/dev/null 2>&1; }
  check "the app takes text into today's note (a tap, the input method's commit)" app_typed
  # M5's memory after the start (60 MB): the process's proportional set size, reported.
  adb shell dumpsys meminfo "$APP_PKG" | tr -d '\r' >"$OUT/app-meminfo.txt"
  app_pss=$(sed -nE 's/^ *TOTAL PSS: *([0-9]+).*/\1/p; s/^ *TOTAL +([0-9]+) .*/\1/p' "$OUT/app-meminfo.txt" | head -n1)
  echo "  M5's memory: the app's PSS after its start ${app_pss:-?} kB (target < 61440 kB)"
  loaded_libs "$APP_PKG" "$ATRAMENT_M4_APP_APK" >"$OUT/app-libs.txt" || true
  qt_quick=$(grep -E -i 'libQt6(Gui|Quick)[^ ]*\.so' "$OUT/app-libs.txt" | tr '\n' ' ' || true)
  if ! grep -q -x libbrulionatrament.so "$OUT/app-libs.txt"; then
    check "the app ($APP_PKG) runs, its libraries read" false
  elif [[ -z $qt_quick ]]; then
    check "M4's gate: the app ($APP_PKG) loaded no QtGui / QtQuick" true
  elif [[ ${ATRAMENT_M4_GATE:-expected} == enforce ]]; then
    check "M4's gate: the app ($APP_PKG) loaded no QtGui / QtQuick (it loaded: $qt_quick)" false
  else
    printf '  \033[33mEXPECTED FAIL\033[0m M4'"'"'s gate: the app (%s) loaded %s— until its C++ leaves QtGui\n' "$APP_PKG" "$qt_quick"
  fi
fi

check "nothing crashed" no_crash
timeout 30 "$SDK/platform-tools/adb" -s "$SERIAL" logcat -d >"$OUT/logcat.txt" 2>/dev/null || true # (a log for the reader only)
# ATRAMENT_EMULATOR_KEEP=1: the emulator stays (for adb by hand) until $OUT/keep is removed, an
# hour at most (steam-run's sandbox ends it with this script).
if [[ ${ATRAMENT_EMULATOR_KEEP:-0} == 1 ]]; then
  touch "$OUT/keep"
  info "Keeping the emulator ($SERIAL) until $OUT/keep is removed"
  for _ in $(seq 1 720); do [[ -e $OUT/keep ]] || break; sleep 5; done
fi
if ((failures)); then
  info "$failures check(s) failed — $OUT"
  exit 1
fi
info "All checks passed — $OUT"
