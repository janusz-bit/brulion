#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Builds Atrament's gallery as an APK with no Qt (docs/ATRAMENT.md "M4, step 2"):
# src/atrament/android/apk, a Gradle project whose native part is Atrament and HarfBuzz alone.
# The SDK, the NDK and Gradle are those of scripts/android-build.sh (it installs them); this
# script only builds. With --check it also checks the APK: its native libraries link no Qt.
#
# Usage: scripts/atrament-android.sh [--check] [--install]
#
# Environment (all optional):
#   ANDROID_SDK_ROOT       Android SDK (else ANDROID_HOME, else ~/.cache/brulion-android-sdk)
#   NDK_VERSION            default 27.2.12479018
#   ATRAMENT_ANDROID_ABIS  ABIs, space separated (default "x86_64 arm64-v8a")
#   ATRAMENT_ANDROID_BUILD build directory (default build-atrament-android)
#   GRADLE                 the gradle program (default: Gradle 9.5.1 of ~/.gradle's wrapper, else nixpkgs')
#   JAVA_HOME              JDK 21 (default: nixpkgs' jdk21_headless)
#   ATRAMENT_WGPU_ROOT     wgpu-native for Android (scripts/wgpu-native-android.sh; default its
#                          ~/.cache/brulion-wgpu-native/v29.0.1.1 when there): the GPU renderer
set -euo pipefail

SCRIPT=$(readlink -f -- "$0")
ROOT=$(dirname -- "$(dirname -- "$SCRIPT")")
die() { echo "atrament-android: $*" >&2; exit 1; }

check=0
install=0
for a in "$@"; do
  case $a in
    --check) check=1 ;;
    --install) install=1 ;;
    -h|--help) sed -n '3,17p' "$SCRIPT" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option: $a" ;;
  esac
done

# NixOS: the NDK's and aapt2's prebuilt binaries run through nix-ld; the JDK from nixpkgs.
if [[ -e /etc/NIXOS && -z ${ATRAMENT_ANDROID_IN_NIX_SHELL:-} ]]; then
  [[ -e /lib64/ld-linux-x86-64.so.2 ]] || die "NixOS without nix-ld: the NDK and aapt2 are prebuilt binaries"
  export ATRAMENT_ANDROID_IN_NIX_SHELL=1
  exec nix shell nixpkgs#jdk21_headless nixpkgs#unzip --command bash "$SCRIPT" "$@"
fi

export ANDROID_SDK_ROOT=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/.cache/brulion-android-sdk}}
export ANDROID_HOME=$ANDROID_SDK_ROOT
export NDK_VERSION=${NDK_VERSION:-27.2.12479018}
ATRAMENT_ANDROID_BUILD=$(readlink -m -- "${ATRAMENT_ANDROID_BUILD:-$ROOT/build-atrament-android}")
export ATRAMENT_ANDROID_BUILD
# The GPU renderer's wgpu-native (scripts/wgpu-native-android.sh), when built: linked in.
if [[ -z ${ATRAMENT_WGPU_ROOT:-} && -d $HOME/.cache/brulion-wgpu-native/v29.0.1.1 ]]; then
  export ATRAMENT_WGPU_ROOT=$HOME/.cache/brulion-wgpu-native/v29.0.1.1
fi
[[ -d $ANDROID_SDK_ROOT/ndk/$NDK_VERSION ]] ||
  die "no NDK $NDK_VERSION in $ANDROID_SDK_ROOT (scripts/android-build.sh installs it)"
if [[ -z ${JAVA_HOME:-} ]]; then
  JAVA_HOME=$(dirname -- "$(dirname -- "$(readlink -f -- "$(command -v java)")")")
fi
export JAVA_HOME

gradle=${GRADLE:-}
if [[ -z $gradle ]]; then
  for g in "$HOME"/.gradle/wrapper/dists/gradle-9.5.1-bin/*/gradle-9.5.1/bin/gradle; do
    [[ -x $g ]] && gradle=$g
  done
fi
[[ -n $gradle ]] || gradle="nix run nixpkgs#gradle --"
mkdir -p -- "$ATRAMENT_ANDROID_BUILD"
echo "sdk $ANDROID_SDK_ROOT, ndk $NDK_VERSION, build $ATRAMENT_ANDROID_BUILD"
# (The Gradle project's own cache in the build directory too: the source tree stays clean.)
$gradle --offline --console=plain --no-daemon -p "$ROOT/src/atrament/android/apk" \
  --project-cache-dir "$ATRAMENT_ANDROID_BUILD/gradle-cache" assembleDebug

apk=$ATRAMENT_ANDROID_BUILD/gradle/outputs/apk/debug/atrament-gallery-debug.apk
[[ -f $apk ]] || apk=$(find "$ATRAMENT_ANDROID_BUILD/gradle/outputs/apk" -name '*.apk' | head -n1)
[[ -f $apk ]] || die "no APK was built"
cp -- "$apk" "$ATRAMENT_ANDROID_BUILD/atrament-gallery.apk"
apk=$ATRAMENT_ANDROID_BUILD/atrament-gallery.apk
echo "APK: $apk ($(du -h -- "$apk" | cut -f1))"

if ((check)); then
  # M4's gate: no Qt library in the APK, and the gallery's library needs none.
  libs=$(unzip -Z1 -- "$apk" | grep '^lib/' || true)
  echo "$libs"
  if grep -qi 'qt' <<<"$libs"; then die "a Qt library is in the APK"; fi
  readelf=$(find "$ANDROID_SDK_ROOT/ndk/$NDK_VERSION/toolchains/llvm/prebuilt" -name llvm-readelf | head -n1)
  tmp=$(mktemp -d)
  trap 'rm -rf -- "$tmp"' EXIT
  unzip -q -o -- "$apk" 'lib/*' -d "$tmp"
  for so in "$tmp"/lib/*/*.so; do
    needed=$("$readelf" -d "$so" | grep NEEDED || true)
    echo "${so#"$tmp"/}: $(grep -o '\[[^]]*\]' <<<"$needed" | tr '\n' ' ')"
    if grep -qi 'qt' <<<"$needed"; then die "$so links Qt"; fi
  done
  echo "no Qt in the APK"
fi

if ((install)); then
  "$ANDROID_SDK_ROOT/platform-tools/adb" install -r "$apk"
fi
