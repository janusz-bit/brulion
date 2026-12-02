#!/usr/bin/env bash
# tst_atrament_android_keep.sh <scripts/atrament-android-keep.py>
# R8's keep rules of the APK without Qt Quick come from the classes its native libraries name: each
# form (a FindClass name, a signature's L…;, a dotted one, an inner class) kept, a package's prefix
# not a class, our own package by its fixed rule; `check` fails on a class a library names that the
# rules do not keep. 77: no python3.
set -u
script="$1"
command -v python3 >/dev/null 2>&1 || { echo "no python3: skipped"; exit 77; }
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*"; exit 1; }
printf 'x\0org/qtproject/qt/android/QtNative\0(Lorg/qtproject/qt/android/QtLoader;I)V\0' >"$tmp/core.so"
# shellcheck disable=SC2016 # ($Ready: an inner Java class's name, not an expansion)
printf 'org.qtproject.qt.android.extras.QtAndroidBinder\0org/qtproject/qt/android/QtNative$Ready\0' >>"$tmp/core.so"
printf 'org/qtproject/qt/android/\0io/github/januszbit/atrament/AtramentView\0żółw\0' >>"$tmp/core.so"
printf 'org/qtproject/qt/android/network/QtNetwork\0' >"$tmp/network.so"
python3 "$script" rules "$tmp/core.so" >"$tmp/rules.pro" || fail "rules"
# shellcheck disable=SC2016 # (the same inner class, literally)
for c in org.qtproject.qt.android.QtNative org.qtproject.qt.android.QtLoader \
         org.qtproject.qt.android.extras.QtAndroidBinder 'org.qtproject.qt.android.QtNative$Ready'; do
    grep -qxF -- "-keep class $c { *; }" "$tmp/rules.pro" || fail "$c not kept: $(cat "$tmp/rules.pro")"
done
grep -qF -- '-keep class io.github.januszbit.** { *; }' "$tmp/rules.pro" || fail "our own Java not kept"
[[ $(grep -c '^-keep class org' "$tmp/rules.pro") == 4 ]] || fail "more than the four classes: $(cat "$tmp/rules.pro")"
python3 "$script" check "$tmp/rules.pro" "$tmp/core.so" || fail "its own rules do not keep what it names"
out=$(python3 "$script" check "$tmp/rules.pro" "$tmp/core.so" "$tmp/network.so") && fail "a class outside the rules passed"
grep -qF 'not kept: org.qtproject.qt.android.network.QtNetwork' <<<"$out" || fail "the class not named: $out"
echo "ok"
