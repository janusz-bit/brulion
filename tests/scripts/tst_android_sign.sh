#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Tests `nix run .#brulion-android-sign` (nix/packages/android-sign.nix), which signs an APK or an
# AAB of the Tauri v2 Android app with the release key or Google Play's upload key at run time.
#
#   1. Its text: --help and the package's source name the build of today
#      (scripts/tauri-android-build.sh, dist-android-tauri/) and nothing of the build removed with
#      the C++/Qt code (`nix build .#brulion-android`, scripts/android-build.sh, result/…); every
#      path of the repository --help names exists; the signing variables it names are exactly the
#      ones scripts/tauri-android-build.sh reads, and every secret
#      .github/workflows/tauri-android.yml hands to that script is among them.
#   2. Its arguments: what it refuses, with a message that says why.
#   3. Real signing with throwaway keys made by keytool, each run with an environment of its own
#      (`env -i`), judged by the certificate the signed file carries (apksigner / jarsigner):
#      the three groups of scripts/tauri-android-build.sh in its order — PLAY_UPLOAD_KEYSTORE_*
#      (only with --play or BRULION_ANDROID_PLAY=1), ANDROID_KEYSTORE_*, QT_ANDROID_KEYSTORE_* —
#      as a path and as base64, a group never borrowing another group's password; --keystore and
#      the tool's own variables before them; the password file before the environment before the
#      .password file next to the keystore; the alias; a key password of its own (JKS); the
#      default keystores of scripts/android-new-keystore.sh; a package that is signed already
#      (the build signs with a throwaway key) ends with one signature, not two; 16 KB alignment;
#      paths with Polish letters, spaces and an apostrophe; no password in the output.
#
# The tools (keytool, jarsigner, apksigner, python3) are the ones the built script runs.
# Exits 77 (skipped) without nix, unless BRULION_ANDROID_SIGN names a built brulion-android-sign.
#
# Usage: tests/scripts/tst_android_sign.sh [repository root]
#   BRULION_ANDROID_SIGN=$(nix build --no-link --print-out-paths .#brulion-android-sign)/bin/brulion-android-sign \
#     bash tests/scripts/tst_android_sign.sh
set -euo pipefail

root=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../..}")
package=$root/nix/packages/android-sign.nix
build_script=$root/scripts/tauri-android-build.sh
workflow=$root/.github/workflows/tauri-android.yml
fixture_apk=$root/tests/scripts/fdroid-fixture-apk.py
for file in "$package" "$build_script" "$workflow" "$fixture_apk" "$root/scripts/android-new-keystore.sh"; do
  [[ -f $file ]] || {
    echo "no $file" >&2
    exit 2
  }
done

if [[ -n ${BRULION_ANDROID_SIGN:-} ]]; then
  bin=$(realpath -- "$BRULION_ANDROID_SIGN")
elif command -v nix >/dev/null; then
  store=$(nix --extra-experimental-features 'nix-command flakes' build --no-link --print-out-paths \
    "$root#brulion-android-sign") || {
    echo "nix build .#brulion-android-sign failed" >&2
    exit 1
  }
  bin=$store/bin/brulion-android-sign
else
  echo "SKIP: no nix (and no BRULION_ANDROID_SIGN)"
  exit 77
fi
[[ -x $bin ]] || {
  echo "no executable $bin" >&2
  exit 2
}
# The script's own tools (writeShellApplication puts them at the front of its PATH).
tool_path=$(sed -n 's/^export PATH="\(.*\):\$PATH"$/\1/p' "$bin" | head -n 1)
[[ -z $tool_path ]] || PATH=$tool_path:$PATH
for tool in keytool jarsigner apksigner python3 base64; do
  command -v "$tool" >/dev/null || {
    echo "no $tool (not in the PATH of $bin either)" >&2
    exit 2
  }
done
# English messages, UTF-8 file names (Java cannot open a path with Polish letters in the C locale).
export LC_ALL=C.UTF-8

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

failed=0
pass() { printf 'PASS   : %s\n' "$1"; }
fail() {
  printf 'FAIL!  : %s\n' "$1"
  failed=$((failed + 1))
}
expect() { # <description> <command...>: the command succeeds
  local what=$1
  shift
  if "$@"; then pass "$what"; else fail "$what"; fi
}
refute() { # <description> <command...>: the command fails
  local what=$1
  shift
  if "$@"; then fail "$what"; else pass "$what"; fi
}
has() { grep -qF -- "$1" <<<"$out"; }
show_out() { sed 's/^/         | /' <<<"$out"; }
refused_with() { # <description> <text...>: the last run failed and its output has every text
  local what=$1 text
  shift
  if ((rc == 0)); then
    fail "$what (exit 0)"
    show_out
    return 0
  fi
  for text in "$@"; do
    has "$text" || {
      fail "$what (does not say: $text)"
      show_out
      return 0
    }
  done
  pass "$what"
}

# Passwords of the test's keys; the release key's has what a shell would trip over.
rel_pass="rel 'pass' \"q\" \$x"
play_pass="play-upload-pass"
qt_pass="legacy-qt-pass"
throwaway_pass="throwaway-pass"
store_pass="jks-store-pass"
key_pass="jks-key-pass"
wrong_pass="not-the-password"
secrets=("$rel_pass" "$play_pass" "$qt_pass" "$throwaway_pass" "$store_pass" "$key_pass" "$wrong_pass")

# A folder name with Polish letters, spaces and an apostrophe: every path is quoted or it fails.
work="$tmp/zażółć gęślą 'jaźń'"
home=$work/home
data=$home/.local/share
keys=$work/klucze
outdir=$work/podpisane
mkdir -p "$home" "$data/brulion" "$keys" "$outdir" "$work/cwd" "$work/tmp"

# run_sign [VAR=value...] -- [argument...]: the tool with exactly this environment, in $work/cwd,
# without a terminal to ask for a password on and with a TMPDIR of its own. Sets $out (stdout and
# stderr) and $rc.
leaks=0
run_sign() {
  local envs=() secret
  while [[ $1 != -- ]]; do
    envs+=("$1")
    shift
  done
  shift
  if out=$(cd "$work/cwd" && env -i HOME="$home" TMPDIR="$work/tmp" LC_ALL=C.UTF-8 "${envs[@]}" "$bin" "$@" 2>&1 </dev/null); then
    rc=0
  else
    rc=$?
  fi
  for secret in "${secrets[@]}"; do
    if has "$secret"; then leaks=$((leaks + 1)); fi
  done
}

# --- 1. The text ---------------------------------------------------------------------------------

run_sign -- --help
help=$out
expect "--help succeeds" test "$rc" -eq 0
run_sign -- -h
expect "-h prints the same help" test "$out" = "$help"
out=$help
expect "--help names the build script of today" has "scripts/tauri-android-build.sh"
expect "--help names where that script puts its packages" has "dist-android-tauri/"
expect "--help names the keystore script" has "scripts/android-new-keystore.sh"
expect "--help names the release key's password variable" has "ANDROID_KEYSTORE_PASSWORD"
expect "--help names the upload key's password variable" has "PLAY_UPLOAD_KEYSTORE_STORE_PASS"
expect "--help names --play" has "--play"
expect "the package's source names the build script of today" grep -qF "scripts/tauri-android-build.sh" "$package"

# What left with the C++/Qt build: its Nix package, its build script, its output in ./result.
removed='\.#brulion-android([^-]|$)|scripts/android-build\.sh|result/'
refute "--help names nothing of the removed Qt build" grep -qE -- "$removed" <<<"$help"
refute "the package's source names nothing of the removed Qt build" grep -qE -- "$removed" "$package"

missing=""
while read -r path; do
  [[ -e $root/$path ]] || missing+=" $path"
done < <(grep -oE '(scripts|docs|tests|nix|\.github/workflows)/[A-Za-z0-9_./-]*[A-Za-z0-9]' <<<"$help" | sort -u)
expect "every path of the repository --help names exists (missing:${missing:- none})" test -z "$missing"

# The signing variables of the build: names of the three groups, whole words.
signing_vars() {
  grep -oE '\b(PLAY_UPLOAD_KEYSTORE|QT_ANDROID_KEYSTORE|ANDROID_KEYSTORE|ANDROID_KEY)_[A-Z0-9]+(_[A-Z0-9]+)*\b' "$@" | sort -u
}
signing_vars <<<"$help" >"$tmp/vars-help"
signing_vars "$build_script" >"$tmp/vars-build"
sed -n 's/^ *\([A-Z0-9_]*KEY[A-Z0-9_]*\): \${{.*secrets\..*/\1/p' "$workflow" | sort -u >"$tmp/vars-workflow"
only_help=$(comm -23 "$tmp/vars-help" "$tmp/vars-build" | tr '\n' ' ')
only_build=$(comm -13 "$tmp/vars-help" "$tmp/vars-build" | tr '\n' ' ')
only_workflow=$(comm -13 "$tmp/vars-help" "$tmp/vars-workflow" | tr '\n' ' ')
expect "the build script reads signing variables" test -s "$tmp/vars-build"
expect "the workflow hands signing secrets to the build" test -s "$tmp/vars-workflow"
expect "every signing variable --help names is one the build script reads (not: ${only_help:-none})" \
  test -z "$only_help"
expect "--help names every signing variable the build script reads (not: ${only_build:-none})" \
  test -z "$only_build"
expect "--help names every signing secret of the workflow (not: ${only_workflow:-none})" \
  test -z "$only_workflow"

# --- 2. The arguments ----------------------------------------------------------------------------

python3 -I "$fixture_apk" "$work/brulion-1.2.3-arm64-v8a.apk" io.github.januszbit.brulion 10203002 1.2.3 arm64-v8a
apk=$work/brulion-1.2.3-arm64-v8a.apk

run_sign --
refused_with "without an input: fails and shows the usage" "Usage:"
run_sign -- --frobnicate "$apk"
refused_with "an unknown option is refused by name" "--frobnicate"
run_sign -- "$apk" "$apk"
refused_with "a second input is refused" "only one input"
run_sign -- "$work/nie ma.apk"
refused_with "a missing input is refused" "no such file"
cp -- "$apk" "$work/brulion.zip"
run_sign -- "$work/brulion.zip"
refused_with "an input that is neither .apk nor .aab is refused" "neither"
run_sign -- "$apk"
refused_with "without any keystore: says where it looked and how to make one" \
  "brulion-release.jks" "scripts/android-new-keystore.sh"
run_sign -- "$apk" --play
refused_with "--play without any keystore: looks for the upload key" \
  "brulion-play-upload.jks" "scripts/android-new-keystore.sh --play"
run_sign ANDROID_KEYSTORE_FILE="$keys/nie ma.jks" ANDROID_KEYSTORE_PASSWORD="$wrong_pass" -- "$apk"
refused_with "a keystore variable that names no file is refused with the variable's name" \
  "nie ma.jks" "ANDROID_KEYSTORE_FILE"

# --- 3. Real signing -----------------------------------------------------------------------------

# new_key <keystore> <store type> <alias> <CN> <store password> [key password]
new_key() {
  STORE_PASS=$5 KEY_PASS=${6:-$5} keytool -genkeypair -noprompt -keystore "$1" -storetype "$2" \
    -alias "$3" -keyalg RSA -keysize 2048 -validity 30 -dname "CN=$4, O=Brulion test" \
    -storepass:env STORE_PASS -keypass:env KEY_PASS >/dev/null 2>&1 || {
    echo "keytool could not make $1 ($3)" >&2
    exit 2
  }
}
release=$keys/wydanie.jks
play=$keys/play.jks
legacy=$keys/legacy.jks
throwaway=$keys/throwaway.jks
two_pass=$keys/two-passwords.jks
# The release keystore holds two keys: an alias that is not honoured picks no key, or the wrong one.
new_key "$release" PKCS12 brulion "Release" "$rel_pass"
new_key "$release" PKCS12 other "Other" "$rel_pass"
new_key "$play" PKCS12 brulion-upload "Upload" "$play_pass"
new_key "$legacy" PKCS12 brulion-qt "Legacy" "$qt_pass"
new_key "$throwaway" PKCS12 brulion-throwaway "Throwaway" "$throwaway_pass"
new_key "$two_pass" JKS brulion "Two passwords" "$store_pass" "$key_pass"

# An AAB as far as jarsigner cares: a zip. An APK with an uncompressed library at an odd offset.
aab=$work/brulion-1.2.3-tauri.aab
stored_apk=$work/brulion-1.2.3-x86_64.apk
python3 -I "$fixture_apk" "$stored_apk" io.github.januszbit.brulion 10203004 1.2.3 x86_64
python3 -I - "$aab" "$stored_apk" <<'PY'
import sys
import zipfile

with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as aab:
    aab.writestr("BundleConfig.pb", b"\x0a\x00")
    aab.writestr("base/manifest/AndroidManifest.xml", b"not a manifest\n")
    aab.writestr("base/lib/arm64-v8a/libbrulion.so", b"not a library\n")
with zipfile.ZipFile(sys.argv[2], "a") as apk:
    apk.writestr("odd", b"x", compress_type=zipfile.ZIP_STORED)
    apk.writestr("lib/x86_64/libstored.so", b"not a library either\n", compress_type=zipfile.ZIP_STORED)
PY

# signers <file>: the CN of every certificate that signed it, sorted, joined with "+".
signers() {
  [[ -f $1 ]] || return 0
  case $1 in
    *.apk)
      # "Signer #1 certificate DN: …", or "V3.0 Signer: certificate DN: …" without the v1 scheme.
      apksigner verify --print-certs "$1" 2>/dev/null |
        sed -n 's/^[^:]*Signer[^:]*:\{0,1\} certificate DN: CN=\([^,]*\).*/\1/p'
      ;;
    *)
      jarsigner -verify -verbose -certs "$1" 2>/dev/null | sed -n 's/^ *X\.509, CN=\([^,]*\).*/\1/p'
      ;;
  esac | sort -u | paste -sd+
}

# check_sign <description> <the signer's CN, or "refused"> <input> [VAR=value...] [-- option...]
# Signs to a new file in $outdir (left in $signed) and compares who signed it.
n=0
signed=""
check_sign() {
  local what=$1 want=$2 input=$3 envs=() got
  shift 3
  while (($#)) && [[ $1 != -- ]]; do
    envs+=("$1")
    shift
  done
  (($# == 0)) || shift
  n=$((n + 1))
  signed=$outdir/$n.${input##*.}
  run_sign "${envs[@]}" -- "$input" --out "$signed" "$@"
  if [[ $want == refused ]]; then
    if ((rc != 0)) && [[ ! -e $signed ]]; then
      pass "$what"
    else
      fail "$what (exit $rc, signed by: $(signers "$signed"))"
      show_out
    fi
    return 0
  fi
  got=$(signers "$signed")
  if ((rc == 0)) && [[ $got == "$want" ]]; then
    pass "$what"
  else
    fail "$what (exit $rc, signed by: ${got:-nobody}, wanted: $want)"
    show_out
  fi
}

# The environment scripts/android-new-keystore.sh prints for a local build.
release_env=(ANDROID_KEYSTORE_FILE="$release" ANDROID_KEYSTORE_PASSWORD="$rel_pass" ANDROID_KEY_ALIAS=brulion)
play_env=(PLAY_UPLOAD_KEYSTORE_PATH="$play" PLAY_UPLOAD_KEYSTORE_STORE_PASS="$play_pass" PLAY_UPLOAD_KEYSTORE_ALIAS=brulion-upload)
legacy_env=(QT_ANDROID_KEYSTORE_PATH="$legacy" QT_ANDROID_KEYSTORE_STORE_PASS="$qt_pass" QT_ANDROID_KEYSTORE_ALIAS=brulion-qt)

check_sign "ANDROID_KEYSTORE_FILE, _PASSWORD and ANDROID_KEY_ALIAS sign an APK" Release "$apk" "${release_env[@]}"
expect "… and the tool prints the certificate it signed with" has "certificate DN: CN=Release"
expect "… and which variable named the keystore" has "wydanie.jks (\$ANDROID_KEYSTORE_FILE)"
check_sign "ANDROID_KEYSTORE_FILE, _PASSWORD and ANDROID_KEY_ALIAS sign an AAB" Release "$aab" "${release_env[@]}"
check_sign "ANDROID_KEY_ALIAS picks the key (APK)" Other "$apk" "${release_env[@]}" ANDROID_KEY_ALIAS=other
check_sign "ANDROID_KEY_ALIAS picks the key (AAB)" Other "$aab" "${release_env[@]}" ANDROID_KEY_ALIAS=other
check_sign "a wrong ANDROID_KEYSTORE_PASSWORD is refused" refused "$apk" "${release_env[@]}" ANDROID_KEYSTORE_PASSWORD="$wrong_pass"
check_sign "a wrong ANDROID_KEYSTORE_PASSWORD is refused (AAB)" refused "$aab" "${release_env[@]}" ANDROID_KEYSTORE_PASSWORD="$wrong_pass"

check_sign "--play: PLAY_UPLOAD_KEYSTORE_PATH, _STORE_PASS and _ALIAS before the release key (AAB)" Upload "$aab" \
  "${release_env[@]}" "${play_env[@]}" "${legacy_env[@]}" -- --play
check_sign "BRULION_ANDROID_PLAY=1 is --play (APK)" Upload "$apk" \
  "${release_env[@]}" "${play_env[@]}" BRULION_ANDROID_PLAY=1
check_sign "without --play the upload key's variables are not read" Release "$aab" \
  "${release_env[@]}" "${play_env[@]}" "${legacy_env[@]}"
check_sign "--play without an upload key falls back to the release key, as the build does" Release "$apk" \
  "${release_env[@]}" "${legacy_env[@]}" -- --play
check_sign "PLAY_UPLOAD_KEYSTORE_FILE names the upload keystore too" Upload "$apk" \
  PLAY_UPLOAD_KEYSTORE_FILE="$play" PLAY_UPLOAD_KEYSTORE_STORE_PASS="$play_pass" -- --play
check_sign "the release key before the QT_ANDROID_KEYSTORE_* one" Release "$apk" "${legacy_env[@]}" "${release_env[@]}"
check_sign "QT_ANDROID_KEYSTORE_PATH, _STORE_PASS and _ALIAS still sign (APK)" Legacy "$apk" "${legacy_env[@]}"
check_sign "QT_ANDROID_KEYSTORE_FILE names the keystore too (AAB)" Legacy "$aab" \
  QT_ANDROID_KEYSTORE_FILE="$legacy" QT_ANDROID_KEYSTORE_STORE_PASS="$qt_pass"

# A group is taken whole, as in the build script: the release keystore never opens with a password
# that another group's variable holds (here the right one, under the wrong name).
check_sign "the keystore's group gives the password: no other group's is borrowed" refused "$apk" \
  ANDROID_KEYSTORE_FILE="$release" ANDROID_KEY_ALIAS=brulion QT_ANDROID_KEYSTORE_STORE_PASS="$rel_pass"
check_sign "the keystore's group gives the alias: no other group's is borrowed" refused "$apk" \
  ANDROID_KEYSTORE_FILE="$release" ANDROID_KEYSTORE_PASSWORD="$rel_pass" QT_ANDROID_KEYSTORE_ALIAS=other

# CI's form of the keystore: base64 (wrapped lines too), before the group's path as in the build.
check_sign "ANDROID_KEYSTORE_BASE64 signs, before ANDROID_KEYSTORE_FILE" Release "$apk" \
  "${release_env[@]}" ANDROID_KEYSTORE_FILE="$keys/nie ma.jks" ANDROID_KEYSTORE_BASE64="$(base64 -w 40 "$release")"
check_sign "ANDROID_KEYSTORE_BASE64 before another group's path (AAB)" Release "$aab" \
  "${legacy_env[@]}" ANDROID_KEYSTORE_BASE64="$(base64 -w 0 "$release")" ANDROID_KEYSTORE_PASSWORD="$rel_pass" ANDROID_KEY_ALIAS=brulion
check_sign "PLAY_UPLOAD_KEYSTORE_BASE64 signs with --play" Upload "$apk" \
  "${release_env[@]}" PLAY_UPLOAD_KEYSTORE_BASE64="$(base64 -w 0 "$play")" PLAY_UPLOAD_KEYSTORE_STORE_PASS="$play_pass" -- --play
check_sign "QT_ANDROID_KEYSTORE_BASE64 signs" Legacy "$apk" \
  QT_ANDROID_KEYSTORE_BASE64="$(base64 -w 0 "$legacy")" QT_ANDROID_KEYSTORE_STORE_PASS="$qt_pass"
check_sign "a keystore that is not base64 is refused" refused "$apk" \
  "${release_env[@]}" ANDROID_KEYSTORE_BASE64='!!! not base64 !!!'
expect "… with the variable's name" has "ANDROID_KEYSTORE_BASE64"
check_sign "an empty keystore from base64 is refused" refused "$apk" "${release_env[@]}" ANDROID_KEYSTORE_BASE64=" "

# --keystore and the tool's own variable come before the build's; the password and the alias are
# then the first set of the build's groups.
check_sign "--keystore before the environment's keystores" Legacy "$apk" \
  "${release_env[@]}" ANDROID_KEYSTORE_PASSWORD="$qt_pass" ANDROID_KEY_ALIAS=brulion-qt BRULION_ANDROID_KEYSTORE="$play" \
  -- --keystore "$legacy"
check_sign "BRULION_ANDROID_KEYSTORE before the build's keystore variables" Legacy "$apk" \
  "${release_env[@]}" ANDROID_KEYSTORE_PASSWORD="$qt_pass" ANDROID_KEY_ALIAS=brulion-qt BRULION_ANDROID_KEYSTORE="$legacy"
check_sign "--keystore with ANDROID_KEYSTORE_PASSWORD and ANDROID_KEY_ALIAS" Other "$apk" \
  ANDROID_KEYSTORE_PASSWORD="$rel_pass" ANDROID_KEY_ALIAS=other -- --keystore "$release"
check_sign "--keystore: the release key's password before QT_ANDROID_KEYSTORE_STORE_PASS" Release "$aab" \
  ANDROID_KEYSTORE_PASSWORD="$rel_pass" QT_ANDROID_KEYSTORE_STORE_PASS="$wrong_pass" QT_ANDROID_KEYSTORE_ALIAS=brulion \
  -- --keystore "$release"
check_sign "--keystore with QT_ANDROID_KEYSTORE_STORE_PASS and _ALIAS" Legacy "$apk" \
  QT_ANDROID_KEYSTORE_STORE_PASS="$qt_pass" QT_ANDROID_KEYSTORE_ALIAS=brulion-qt -- --keystore "$legacy"
check_sign "--keystore --play: PLAY_UPLOAD_KEYSTORE_STORE_PASS before ANDROID_KEYSTORE_PASSWORD" Upload "$aab" \
  PLAY_UPLOAD_KEYSTORE_STORE_PASS="$play_pass" ANDROID_KEYSTORE_PASSWORD="$wrong_pass" -- --keystore "$play" --play
check_sign "--keystore without --play: PLAY_UPLOAD_KEYSTORE_STORE_PASS is not read" refused "$apk" \
  PLAY_UPLOAD_KEYSTORE_STORE_PASS="$play_pass" -- --keystore "$play"

# The alias: the option, the tool's variable, the build's.
check_sign "--alias before BRULION_ANDROID_KEY_ALIAS and ANDROID_KEY_ALIAS" Other "$apk" \
  "${release_env[@]}" BRULION_ANDROID_KEY_ALIAS=brulion -- --alias other
check_sign "BRULION_ANDROID_KEY_ALIAS before ANDROID_KEY_ALIAS" Other "$aab" \
  "${release_env[@]}" BRULION_ANDROID_KEY_ALIAS=other
check_sign "without an alias: the keystore's only key (APK)" Upload "$apk" \
  PLAY_UPLOAD_KEYSTORE_STORE_PASS="$play_pass" -- --keystore "$play" --play
check_sign "without an alias: the keystore's only key (AAB)" Legacy "$aab" \
  QT_ANDROID_KEYSTORE_STORE_PASS="$qt_pass" -- --keystore "$legacy"

# The password: a given file, then the environment, then the file next to the keystore.
printf '%s\n' "$rel_pass" >"$work/hasło wydania.txt"
printf '%s\n' "$play_pass" >"$work/hasło play.txt"
printf '%s\n' "$throwaway_pass" >"$work/hasło throwaway.txt"
printf '%s\n' "$wrong_pass" >"$work/złe hasło.txt"
check_sign "--password-file before ANDROID_KEYSTORE_PASSWORD (APK)" Release "$apk" \
  "${release_env[@]}" ANDROID_KEYSTORE_PASSWORD="$wrong_pass" -- --password-file "$work/hasło wydania.txt"
check_sign "--password-file before ANDROID_KEYSTORE_PASSWORD (AAB)" Release "$aab" \
  "${release_env[@]}" ANDROID_KEYSTORE_PASSWORD="$wrong_pass" -- --password-file "$work/hasło wydania.txt"
check_sign "BRULION_ANDROID_KEYSTORE_PASSWORD_FILE before ANDROID_KEYSTORE_PASSWORD" Release "$apk" \
  "${release_env[@]}" ANDROID_KEYSTORE_PASSWORD="$wrong_pass" BRULION_ANDROID_KEYSTORE_PASSWORD_FILE="$work/hasło wydania.txt"
check_sign "--password-file before BRULION_ANDROID_KEYSTORE_PASSWORD_FILE" Release "$apk" \
  "${release_env[@]}" BRULION_ANDROID_KEYSTORE_PASSWORD_FILE="$work/złe hasło.txt" -- --password-file "$work/hasło wydania.txt"
check_sign "a password file with the wrong password is refused, whatever the environment holds" refused "$apk" \
  "${release_env[@]}" -- --password-file "$work/złe hasło.txt"
check_sign "--password-file before PLAY_UPLOAD_KEYSTORE_STORE_PASS" Upload "$aab" \
  "${play_env[@]}" PLAY_UPLOAD_KEYSTORE_STORE_PASS="$wrong_pass" -- --play --password-file "$work/hasło play.txt"
check_sign "a password file that is not there is refused" refused "$apk" \
  "${release_env[@]}" -- --password-file "$work/nie ma.txt"
printf '%s\n' "$wrong_pass" >"$keys/wydanie.password"
check_sign "ANDROID_KEYSTORE_PASSWORD before the .password file next to the keystore" Release "$apk" "${release_env[@]}"
check_sign "PLAY_UPLOAD_KEYSTORE_STORE_PASS before the .password file next to the keystore" Upload "$apk" \
  "${play_env[@]}" -- --play
check_sign "without another password the .password file is read (here: a wrong one)" refused "$apk" \
  ANDROID_KEYSTORE_FILE="$release" ANDROID_KEY_ALIAS=brulion
printf '%s\n' "$rel_pass" >"$keys/wydanie.password"
check_sign "the .password file next to the keystore signs (APK)" Release "$apk" \
  ANDROID_KEYSTORE_FILE="$release" ANDROID_KEY_ALIAS=brulion
check_sign "the .password file next to the keystore signs (AAB)" Other "$aab" -- --keystore "$release" --alias other
rm -f -- "$keys/wydanie.password"
check_sign "no password anywhere and nobody to ask: refused" refused "$apk" \
  ANDROID_KEYSTORE_FILE="$release" ANDROID_KEY_ALIAS=brulion

# A key password of its own (a JKS keystore; PKCS12 has one password).
check_sign "ANDROID_KEY_PASSWORD opens a key with a password of its own (APK)" "Two passwords" "$apk" \
  ANDROID_KEYSTORE_FILE="$two_pass" ANDROID_KEYSTORE_PASSWORD="$store_pass" ANDROID_KEY_PASSWORD="$key_pass" ANDROID_KEY_ALIAS=brulion
check_sign "ANDROID_KEY_PASSWORD opens a key with a password of its own (AAB)" "Two passwords" "$aab" \
  ANDROID_KEYSTORE_FILE="$two_pass" ANDROID_KEYSTORE_PASSWORD="$store_pass" ANDROID_KEY_PASSWORD="$key_pass" ANDROID_KEY_ALIAS=brulion
check_sign "PLAY_UPLOAD_KEYSTORE_KEY_PASS does the same with --play" "Two passwords" "$aab" \
  PLAY_UPLOAD_KEYSTORE_PATH="$two_pass" PLAY_UPLOAD_KEYSTORE_STORE_PASS="$store_pass" PLAY_UPLOAD_KEYSTORE_KEY_PASS="$key_pass" \
  PLAY_UPLOAD_KEYSTORE_ALIAS=brulion -- --play
check_sign "QT_ANDROID_KEYSTORE_KEY_PASS does the same" "Two passwords" "$apk" \
  QT_ANDROID_KEYSTORE_PATH="$two_pass" QT_ANDROID_KEYSTORE_STORE_PASS="$store_pass" QT_ANDROID_KEYSTORE_KEY_PASS="$key_pass"
check_sign "a wrong ANDROID_KEY_PASSWORD is refused" refused "$apk" \
  ANDROID_KEYSTORE_FILE="$two_pass" ANDROID_KEYSTORE_PASSWORD="$store_pass" ANDROID_KEY_PASSWORD="$wrong_pass"

# The default keystores are the ones scripts/android-new-keystore.sh makes, with and without --play.
cp -- "$legacy" "$data/brulion/brulion-release.jks"
cp -- "$play" "$data/brulion/brulion-play-upload.jks"
printf '%s\n' "$qt_pass" >"$data/brulion/brulion-release.password"
printf '%s\n' "$play_pass" >"$data/brulion/brulion-play-upload.password"
check_sign "the default keystore: ~/.local/share/brulion/brulion-release.jks" Legacy "$apk"
check_sign "the default keystore with --play: brulion-play-upload.jks" Upload "$aab" -- --play
mkdir -p "$work/dane/brulion"
cp -- "$play" "$work/dane/brulion/brulion-release.jks"
check_sign "the default keystore follows XDG_DATA_HOME, the password from the environment" Upload "$apk" \
  XDG_DATA_HOME="$work/dane" ANDROID_KEYSTORE_PASSWORD="$play_pass"

# What the build made is signed already (a throwaway key without the release key): the signed copy
# carries the new signature alone.
check_sign "a throwaway-signed APK" Throwaway "$apk" -- --keystore "$throwaway" --password-file "$work/hasło throwaway.txt"
check_sign "… signed again carries the release key's signature alone" Release "$signed" "${release_env[@]}"
check_sign "a throwaway-signed AAB" Throwaway "$aab" -- --keystore "$throwaway" --password-file "$work/hasło throwaway.txt"
check_sign "… signed again carries the release key's signature alone" Release "$signed" "${release_env[@]}"
resigned=$signed
check_sign "… and again with the upload key (an alias that begins alike)" Upload "$resigned" "${play_env[@]}" -- --play
expect "a signed AAB keeps every file of the bundle" python3 -I - "$aab" "$signed" <<'PY'
import sys
import zipfile

def files(path):
    with zipfile.ZipFile(path) as bundle:
        assert bundle.testzip() is None, path
        return {i.filename: bundle.read(i) for i in bundle.infolist() if not i.filename.startswith("META-INF/")}

before, after = files(sys.argv[1]), files(sys.argv[2])
if before != after:
    sys.exit(f"the bundle changed: {sorted(before)} -> {sorted(after)}")
PY

# 16 KB pages: an uncompressed library of the signed APK starts at a multiple of 16384.
check_sign "an APK with an uncompressed library is signed" Release "$stored_apk" "${release_env[@]}"
expect "… and the library is aligned for 16 KB pages" python3 -I - "$signed" <<'PY'
import struct
import sys
import zipfile

with open(sys.argv[1], "rb") as raw, zipfile.ZipFile(raw) as apk:
    info = apk.getinfo("lib/x86_64/libstored.so")
    assert info.compress_type == zipfile.ZIP_STORED
    raw.seek(info.header_offset)
    name_length, extra_length = struct.unpack("<HH", raw.read(30)[26:30])
    offset = info.header_offset + 30 + name_length + extra_length
    if offset % 16384:
        sys.exit(f"libstored.so at {offset}")
PY

# Where the signed copy goes: the current folder, under the input's name without "-unsigned".
mkdir -p "$work/dist-android-tauri" "$work/outputs"
cp -- "$apk" "$work/dist-android-tauri/brulion-1.2.3-arm64-v8a.apk"
cp -- "$apk" "$work/outputs/app-universal-release-unsigned.apk"
cp -- "$aab" "$work/cwd/brulion-1.2.3-tauri.aab"
run_sign "${release_env[@]}" -- "$work/dist-android-tauri/brulion-1.2.3-arm64-v8a.apk"
expect "the signed copy of dist-android-tauri/<name>.apk is ./<name>.apk" \
  test "$rc:$(signers "$work/cwd/brulion-1.2.3-arm64-v8a.apk")" = 0:Release
expect "… and the tool says where it is" has "signed: ./brulion-1.2.3-arm64-v8a.apk"
run_sign "${release_env[@]}" -- "$work/outputs/app-universal-release-unsigned.apk"
expect "the signed copy of Gradle's <name>-unsigned.apk is ./<name>.apk" \
  test "$rc:$(signers "$work/cwd/app-universal-release.apk")" = 0:Release
before=$(sha256sum <"$work/cwd/brulion-1.2.3-tauri.aab")
run_sign "${release_env[@]}" -- brulion-1.2.3-tauri.aab
refused_with "an input in the current folder is not signed over itself (needs --out)" "--out"
expect "… and stays as it was" test "$(sha256sum <"$work/cwd/brulion-1.2.3-tauri.aab")" = "$before"

expect "no password was ever printed ($leaks runs printed one)" test "$leaks" -eq 0
expect "nothing is left in TMPDIR (a keystore decoded from base64 least of all)" \
  test -z "$(find "$work/tmp" -mindepth 1 -print -quit)"

echo
if ((failed)); then
  echo "$failed check(s) FAILED"
  exit 1
fi
echo "All checks passed"
