#!/usr/bin/env bash
# The Rust gallery's APK (build-apk.sh) on an Android emulator, headless (no window, no audio), on
# a private AVD and port so it runs beside other emulators — never a phone (only this emulator's
# serial is ever addressed): installed, started, its first frame drawn by wgpu and checked against
# the CPU renderer (the app's files/check.txt, read with run-as), a screenshot with a drawn gallery
# in it, a tap on the "Kontrolki" tab changing it; the semantic tree as Android's accessibility
# services see it (AccessKit's virtual views, read by `uiautomator dump`); the input method — the
# check's own (testime/, driven by broadcasts) composing Polish into the search field, Gboard's
# autocorrections (a composing region replaced, a delete and a commit in one batch), reading the
# text back, select all, copy to and paste from the system clipboard; then the services through
# JNI (the clipboard read back, a URL in its app, the share sheet); and nothing crashed. The SDK, the emulator and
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
ime_apk=$(dirname "$apk")/atrament-test-ime.apk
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
    adb logcat -d -b all >"$out/logcat-last.txt" 2>/dev/null || true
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
# A first boot (the data wiped) restarts the system now and then soon after it says it booted:
# on only once system_server has kept its process for 15 s.
system_server() { adb shell pidof system_server 2>/dev/null | tr -d '\r'; }
last=$(system_server) steady=0
for _ in $(seq 1 60); do
    sleep 1
    now=$(system_server)
    if [[ -n $now && $now == "$last" ]]; then steady=$((steady + 1)); else steady=0 last=$now; fi
    [[ $steady -ge 15 && $(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r') == 1 ]] && break
done
adb shell input keyevent 82 >/dev/null 2>&1 || true
adb shell settings put global window_animation_scale 0
adb shell settings put global transition_animation_scale 0
echo "booted: API $(adb shell getprop ro.build.version.sdk | tr -d '\r')"
fail=0
booted_system=$(system_server)
check() {
    if "${@:2}"; then echo "  ok   $1"; else
        echo "  FAIL $1"
        fail=1
        [[ $(system_server) == "$booted_system" ]] || echo "       (the emulator's system restarted meanwhile: system_server $booted_system → $(system_server))"
    fi
}
adb install -r -g "$apk" >/dev/null
adb logcat -c
adb shell am start -W -n "$pkg/io.brulion.atrament.AtramentActivity" >/dev/null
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

# The accessibility tree (uiautomator: an accessibility service of its own, so AccessKit's adapter
# is asked for the tree): one line per node — class, text, description, bounds, focused.
nodes() {
    adb shell uiautomator dump /sdcard/atrament-ui.xml >/dev/null 2>&1 || true
    adb shell cat /sdcard/atrament-ui.xml 2>/dev/null | python3 -I -c '
import sys, re, html
for m in re.finditer(r"<node [^>]*>", sys.stdin.read()):
    n = m.group(0)
    g = lambda k: html.unescape(re.search(" " + k + "=\"([^\"]*)\"", n).group(1))
    print("\t".join([g("class"), g("text"), g("content-desc"), g("bounds"), g("focused")]))'
}
# The centre of the first node whose description (or text) is $1.
centre() {
    awk -F'\t' -v name="$1" '$3 == name || $2 == name { print $4; exit }' | python3 -I -c '
import sys, re
b = [int(x) for x in re.findall(r"-?\d+", sys.stdin.read())]
print((b[0] + b[2]) // 2, (b[1] + b[3]) // 2) if len(b) == 4 else print("")'
}
field_text() { nodes | awk -F'\t' -v name="$1" '$3 == name { print $2; exit }'; }
nodes >"$out/nodes.txt"
check "the tree: the window named" grep -qP '\tAtrament — galeria\t' "$out/nodes.txt"
check "the tree: the sections' tab list and its tabs" \
    bash -c "grep -qP '^android.widget.TabWidget\t\tSekcje\t' '$out/nodes.txt' && grep -qP '\tKontrolki\t' '$out/nodes.txt'"
read -r x y <<<"$(centre Kontrolki <"$out/nodes.txt")"
adb shell input tap "$x" "$y"
sleep 1.5
nodes >"$out/nodes-controls.txt"
check "the tree: buttons, a switch, a slider with its value, the text fields" bash -c "
    grep -qP '^android.widget.Button\t\tZapisz\t' '$out/nodes-controls.txt' &&
    grep -qP '^android.widget.ToggleButton\t\tSynchronizacja w tle\t' '$out/nodes-controls.txt' &&
    grep -qP '^android.widget.SeekBar\t100 %\tRozmiar tekstu\t' '$out/nodes-controls.txt' &&
    grep -qP '^android.widget.EditText\t\tSzukaj\t' '$out/nodes-controls.txt'"

# (Each part's log kept before the next clears it.)
keep_log() { adb logcat -d -b all >>"$out/logcat.txt" 2>/dev/null || true; }
: >"$out/logcat.txt"
# The input method: the check's own, chosen for the emulator's user.
adb install -r "$ime_apk" >/dev/null
for _ in $(seq 1 20); do
    adb shell ime list -a -s | tr -d '\r' | grep -qx 'io.brulion.atrament.testime/.TestIme' && break
    sleep 0.5
done
adb shell ime enable io.brulion.atrament.testime/.TestIme >/dev/null
adb shell ime set io.brulion.atrament.testime/.TestIme >/dev/null
ime() { # ime <op> [text] [a] [b]
    local args=(--es op "$1")
    [[ -n ${2:-} ]] && args+=(--es text64 "$(printf %s "$2" | base64 -w0)")
    [[ -n ${3:-} ]] && args+=(--ei a "$3")
    [[ -n ${4:-} ]] && args+=(--ei b "$4")
    adb shell am broadcast -p io.brulion.atrament.testime -a io.brulion.atrament.testime.OP "${args[@]}" >/dev/null
}
# What the input method last read back (report): before, after, selected, clip (decoded).
reported() {
    adb logcat -d -s AtramentTestIme:I | tr -d '\r' | grep 'report before=' | tail -1 | python3 -I -c '
import sys, re, base64
line = sys.stdin.read()
for k in ("before", "after", "selected", "clip"):
    m = re.search(" " + k + r"=(\S+)", line)
    v = m.group(1) if m else "-"
    print(k + "=" + ("" if v == "-" else base64.b64decode(v).decode()))'
}
keep_log
adb logcat -c
read -r x y <<<"$(centre Szukaj <"$out/nodes-controls.txt")"
adb shell input tap "$x" "$y"
sleep 1.5
starts() { adb logcat -d -s AtramentTestIme:I | grep -c ' start inputType=' || true; }
editor=$(adb logcat -d -s AtramentTestIme:I | tr -d '\r' | grep -o 'start inputType=[0-9]* imeOptions=[0-9]*' | tail -1)
check "a tap on the field starts the input method on it ($editor)" grep -q 'inputType=[1-9]' <<<"$editor"
started=$(starts)
typed=""
for c in z a ż ó ł ć; do
    typed+=$c
    ime compose "$typed"
done
check "a composition in progress is the field's text ($(field_text Szukaj))" test "$(field_text Szukaj)" == "zażółć"
ime commit "zażółć "
ime compose "gęś"
ime finish
# Gboard's autocorrections: a delete before the caret and a commit in one batch; a composing
# region set over a typed word, then the correction committed in its place.
ime correct "gęślą" 3
ime commit " jazn"
ime region "" 13 17
ime commit "jaźń"
sleep 0.5
check "Polish composed, corrected and committed ($(field_text Szukaj))" test "$(field_text Szukaj)" == "zażółć gęślą jaźń"
check "typing never restarted the input method ($(($(starts) - started)) restarts)" test "$(starts)" -eq "$started"
ime report
sleep 0.5
check "the input method reads the text before the caret back" grep -qx 'before=zażółć gęślą jaźń' <(reported)
# Select all and copy (the input method's context menu: the app's shortcuts), the clipboard read
# by the input method; another text put on the clipboard, pasted at the field's start.
ime menu "" 16908319
ime menu "" 16908321
sleep 0.5
ime report
sleep 0.5
check "select all and copy put the field's text on the system clipboard" grep -qx 'clip=zażółć gęślą jaźń' <(reported)
ime clip "Schowek z zewnątrz: żółć "
ime select "" 0 0
ime menu "" 16908322
sleep 0.5
check "a paste from the system clipboard ($(field_text Szukaj))" \
    test "$(field_text Szukaj)" == "Schowek z zewnątrz: żółć zażółć gęślą jaźń"
# A key with a character from the input method (sendKeyEvent: winit has no character for its
# virtual device) goes in as text.
ime key "" 29 0
sleep 0.5
check "a key event from the input method types its letter" \
    test "$(field_text Szukaj)" == "Schowek z zewnątrz: żółć azażółć gęślą jaźń"
adb shell ime reset >/dev/null 2>&1 || true

# The services through JNI: the app started again with the check's extra.
keep_log
adb logcat -c
adb shell run-as "$pkg" rm -f files/services.txt
adb shell am start -S -W -n "$pkg/io.brulion.atrament.AtramentActivity" --es atrament.check services >/dev/null
services=""
for _ in $(seq 1 30); do
    services=$(adb shell run-as "$pkg" cat files/services.txt 2>/dev/null | tr -d '\r' || true)
    [[ $services == *share* ]] && break
    sleep 1
done
echo "$services" | sed 's/^/  services: /'
check "the clipboard written and read back through ClipboardManager" grep -qx 'clipboard true' <<<"$services"
adb logcat -d >"$out/logcat-services.txt" 2>/dev/null || true
check "a URL handed to its app (ACTION_VIEW)" bash -c "grep -qx 'open_url true' <<<'$services' &&
    grep -q 'START u0 {act=android.intent.action.VIEW dat=https://example.org/' '$out/logcat-services.txt'"
check "the share sheet shown (ACTION_SEND in the chooser)" bash -c "grep -qx 'share true' <<<'$services' &&
    grep -q 'act=android.intent.action.CHOOSER' '$out/logcat-services.txt'"

keep_log
check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal|panicked' '$out/logcat.txt' >/dev/null"
grep -E "RustStdoutStderr" "$out/logcat.txt" | head -5 || true
exit $fail
