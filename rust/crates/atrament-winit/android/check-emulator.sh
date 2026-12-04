#!/usr/bin/env bash
# The Rust gallery's APK (build-apk.sh) on an Android emulator, headless (no window, no audio), on
# a private AVD and port so it runs beside other emulators — never a phone (only this emulator's
# serial is ever addressed): installed, started, its first frame drawn by wgpu and checked against
# the CPU renderer (the app's files/check.txt, read with run-as), a screenshot with a drawn gallery
# in it, a tap on the "Kontrolki" tab changing it, and nothing crashed. The SDK, the emulator and
# the system image are the C++ emulator test's ($ATRAMENT_ANDROID_SDK, default
# ~/.cache/brulion-android-sdk; scripts/atrament-android-emulator-test.sh).
#   rust/crates/atrament-winit/android/check-emulator.sh [apk]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
rust=$(cd "$here/../../.." && pwd)
if [[ -e /etc/NIXOS && -z ${ATRAMENT_RS_IN_NIX_SHELL:-} ]]; then
    export ATRAMENT_RS_IN_NIX_SHELL=1
    exec nix shell nixpkgs#jdk21_headless nixpkgs#python3 --command bash "$0" "$@"
fi
apk=$(readlink -m -- "${1:-$rust/target-cross/apk/atrament-gallery-x86_64.apk}")
[[ -f $apk ]] || { echo "no APK at $apk (build-apk.sh)" >&2; exit 1; }
sdk=${ATRAMENT_ANDROID_SDK:-$HOME/.cache/brulion-android-sdk}
# (The emulator finds its system image through these: never a profile's other SDK.)
export ANDROID_SDK_ROOT=$sdk ANDROID_HOME=$sdk
port=${ATRAMENT_RS_EMULATOR_PORT:-5582}
serial=emulator-$port
pkg=io.brulion.atrament.gallery
out=$rust/target-cross/apk/emulator
mkdir -p "$out"
export ANDROID_USER_HOME=$HOME/.cache/brulion-android-user-atrament-rs
export ANDROID_AVD_HOME=$ANDROID_USER_HOME/avd
mkdir -p "$ANDROID_AVD_HOME"
# (One run at a time; the lock's descriptor closed for the adb server and the emulator, which
# outlive the run.)
exec 9>"$ANDROID_USER_HOME/run.lock"
flock 9
avd=atrament-rs-36
if [[ ! -f $ANDROID_AVD_HOME/$avd.ini ]]; then
    # (avdmanager's device list can be unreadable in a copied SDK: the AVD written by hand, a
    # Pixel 6's screen.)
    mkdir -p "$ANDROID_AVD_HOME/$avd.avd"
    printf 'avd.ini.encoding=UTF-8\npath=%s\npath.rel=avd/%s.avd\ntarget=android-36\n' \
        "$ANDROID_AVD_HOME/$avd.avd" "$avd" >"$ANDROID_AVD_HOME/$avd.ini"
    cat >"$ANDROID_AVD_HOME/$avd.avd/config.ini" <<INI
AvdId=$avd
avd.ini.displayname=$avd
abi.type=x86_64
hw.cpu.arch=x86_64
hw.cpu.ncore=4
hw.ramSize=3072
hw.lcd.width=1080
hw.lcd.height=2400
hw.lcd.density=420
hw.keyboard=yes
hw.gpu.enabled=yes
hw.gpu.mode=swangle_indirect
image.sysdir.1=system-images/android-36/google_apis/x86_64/
tag.id=google_apis
tag.display=Google APIs
disk.dataPartition.size=4G
showDeviceFrame=no
INI
fi
adb() { "$sdk/platform-tools/adb" -s "$serial" "$@"; }
# (steam-run's FHS shell reads the system's profile again: the SDK's variables given inside it.)
emulator=(env ANDROID_SDK_ROOT="$sdk" ANDROID_HOME="$sdk" ANDROID_USER_HOME="$ANDROID_USER_HOME"
    ANDROID_AVD_HOME="$ANDROID_AVD_HOME" "$sdk/emulator/emulator")
if [[ -e /etc/NIXOS ]] && command -v steam-run >/dev/null; then emulator=(steam-run "${emulator[@]}"); fi
"$sdk/platform-tools/adb" start-server </dev/null >/dev/null 2>&1 9>&- || true
"${emulator[@]}" -avd "$avd" -port "$port" -no-window -no-audio -no-boot-anim -no-snapshot -wipe-data \
    -gpu swangle_indirect >"$out/emulator.log" 2>&1 9>&- &
emulator_pid=$!
cleanup() {
    adb emu kill >/dev/null 2>&1 || true
    sleep 3
    kill "$emulator_pid" 2>/dev/null || true
}
trap cleanup EXIT
timeout 180 "$sdk/platform-tools/adb" -s "$serial" wait-for-device
for _ in $(seq 1 150); do
    [[ $(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r') == 1 ]] && break
    sleep 2
done
adb shell input keyevent 82 >/dev/null 2>&1 || true
adb shell settings put global window_animation_scale 0
adb shell settings put global transition_animation_scale 0
echo "booted: API $(adb shell getprop ro.build.version.sdk | tr -d '\r')"
fail=0
check() { if "${@:2}"; then echo "  ok   $1"; else echo "  FAIL $1"; fail=1; fi; }
adb install -r -g "$apk" >/dev/null
adb logcat -c
adb shell am start -W -n "$pkg/android.app.NativeActivity" >/dev/null
report=""
for _ in $(seq 1 60); do
    report=$(adb shell run-as "$pkg" cat files/check.txt 2>/dev/null | tr -d '\r' || true)
    [[ -n $report ]] && break
    sleep 1
done
echo "  first frame: ${report:-(none)}"
check "the first frame drawn by wgpu, within 2 of the CPU renderer" test "${report:0:2}" == "ok"
shot() { adb exec-out screencap >"$out/$1.raw"; }
pixels() { python3 -I - "$@" <<'PY'
import sys, struct
def load(p):
    d = open(p, 'rb').read()
    w, h, f = struct.unpack('<III', d[:12])
    return w, h, d[16:16 + w * h * 4]
if sys.argv[1] == 'distinct':
    w, h, px = load(sys.argv[2])
    print(len(set(px[i:i + 4] for i in range(0, len(px), 4 * 97))))
elif sys.argv[1] == 'differs':
    w, h, a = load(sys.argv[2]); _, _, b = load(sys.argv[3])
    lo, hi = (h * 8 // 100) * w * 4, (h * 90 // 100) * w * 4
    print(sum(1 for i in range(lo, min(hi, len(a), len(b)), 4 * 13) if a[i:i + 4] != b[i:i + 4]))
elif sys.argv[1] == 'size':
    w, h, _ = load(sys.argv[2]); print(w, h)
PY
}
sleep 2
shot first
check "a drawn gallery on the screen ($(pixels distinct "$out/first.raw") colours)" test "$(pixels distinct "$out/first.raw")" -gt 20
# The "Kontrolki" tab: the sidebar's second row (logical 115, 133; the screen's density scales it).
read -r w h <<<"$(pixels size "$out/first.raw")"
density=$(adb shell wm density | tr -d '\r' | awk '{print $NF}')
scale=$(python3 -c "print($density / 160)")
adb shell input tap "$(python3 -c "print(int(115 * $scale))")" "$(python3 -c "print(int(133 * $scale + 0))")"
sleep 2
shot tapped
check "a tap on the second tab changes the gallery ($(pixels differs "$out/first.raw" "$out/tapped.raw") samples)" \
    test "$(pixels differs "$out/first.raw" "$out/tapped.raw")" -gt 50
adb logcat -d -b all >"$out/logcat.txt" 2>/dev/null || true
check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal|panicked' '$out/logcat.txt' >/dev/null"
grep -iE "wgpu|atrament|RustStdoutStderr" "$out/logcat.txt" | head -5 || true
exit $fail
