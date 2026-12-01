#!/usr/bin/env bash
# Brulion's APK without Qt Quick (docs/ATRAMENT.md "The app's entry", M4's gate): the app's entry on
# Atrament's own Android platform, its C++ on QtCore only.
#
#   scripts/atrament-android-app.sh [--no-build] [--check] [--install]
#
# Builds libbrulionatrament.so (src/app/entry, target brulionatrament) with scripts/android-build.sh
# in build-atrament-android-app (Qt for Android, the SDK and NDK as the app's own build), copies it
# and every library it needs that the system has not (QtCore, libc++_shared, …: read from their
# NEEDED entries) into the APK's jniLibs, and packs src/app/entry/android/apk with Gradle — its Java
# shrunk by R8, kept what the libraries reach through JNI (scripts/atrament-android-keep.py: the
# rules from their strings; the mapping beside the APK, brulion-atrament-mapping.txt).
# --no-build packs what was built; --check lists the APK's libraries and fails on QtQuick or QtQml
# among them (QtGui: reported, M4's gate until the app's C++ leaves it — as tst_atrament_m4gate's
# expected failure; ATRAMENT_M4_GATE=enforce fails on it too); --install installs it with adb.
# Environment: BRULION_ANDROID_ABIS (default x86_64, one ABI), ATRAMENT_R8=0 (the Java not shrunk:
# to compare), the variables of
# scripts/android-build.sh and scripts/atrament-android.sh (ANDROID_SDK_ROOT, NDK_VERSION, GRADLE).
set -euo pipefail

SCRIPT=$(readlink -f -- "$0")
ROOT=$(dirname -- "$(dirname -- "$SCRIPT")")
die() { echo "atrament-android-app: $*" >&2; exit 1; }

build=1 check=0 install=0
for a in "$@"; do
  case $a in
    --no-build) build=0 ;;
    --check) check=1 ;;
    --install) install=1 ;;
    -h|--help) sed -n '3,17p' "$SCRIPT" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option: $a" ;;
  esac
done

ABI=${BRULION_ANDROID_ABIS:-x86_64}
[[ $ABI != *' '* ]] || die "one ABI at a time (BRULION_ANDROID_ABIS=$ABI)"
BUILD=$(readlink -m -- "$ROOT/build-atrament-android-app")
OUT=$BUILD/apk

if ((build)); then
  (cd "$ROOT" && BRULION_ANDROID_ABIS=$ABI BRULION_ANDROID_BUILD_DIR=$BUILD BRULION_ANDROID_TARGETS=brulionatrament \
    BRULION_LOCAL_AI=${BRULION_LOCAL_AI:-OFF} "$ROOT/scripts/android-build.sh")
fi

if [[ -e /etc/NIXOS && -z ${ATRAMENT_ANDROID_IN_NIX_SHELL:-} ]]; then
  [[ -e /lib64/ld-linux-x86-64.so.2 ]] || die "NixOS without nix-ld: the NDK and aapt2 are prebuilt binaries"
  export ATRAMENT_ANDROID_IN_NIX_SHELL=1
  args=(--no-build)
  ((check)) && args+=(--check)
  ((install)) && args+=(--install)
  exec nix shell nixpkgs#jdk21_headless nixpkgs#unzip --command bash "$SCRIPT" "${args[@]}"
fi

export ANDROID_SDK_ROOT=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/.cache/brulion-android-sdk}}
export ANDROID_HOME=$ANDROID_SDK_ROOT
export NDK_VERSION=${NDK_VERSION:-27.2.12479018}
NDK=$ANDROID_SDK_ROOT/ndk/$NDK_VERSION
readelf=$(find "$NDK/toolchains/llvm/prebuilt" -name llvm-readelf | head -n1)
[[ -x $readelf ]] || die "no llvm-readelf in $NDK"
strip=$(dirname -- "$readelf")/llvm-strip
# (Qt for Android's lib/, from the build's Qt6_DIR: <qt>/lib/cmake/Qt6.)
QT_LIB=$(sed -nE 's/^Qt6_DIR:PATH=(.*)\/cmake\/Qt6$/\1/p' "$BUILD/CMakeCache.txt")
[[ -d $QT_LIB ]] || die "no Qt for Android in $QT_LIB (build first)"
case $ABI in
  arm64-v8a) triple=aarch64-linux-android ;;
  x86_64) triple=x86_64-linux-android ;;
  *) die "unknown ABI $ABI" ;;
esac
STL=$NDK/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/$triple/libc++_shared.so

lib=$(find "$BUILD/src/app/entry" -name libbrulionatrament.so | head -n1)
[[ -f $lib ]] || die "no libbrulionatrament.so in $BUILD (build first)"

# The system's libraries (the NDK's stable ones): never packed.
system_lib() {
  case $1 in
    libc.so|libm.so|libdl.so|liblog.so|libandroid.so|libjnigraphics.so|libz.so|libEGL.so|libGLESv2.so|libGLESv3.so|\
    libvulkan.so|libmediandk.so|libOpenSLES.so|libaaudio.so|libnativewindow.so|libsync.so|libbinder_ndk.so|libcamera2ndk.so) return 0 ;;
  esac
  return 1
}
find_lib() { # <soname> → its path
  for dir in "$QT_LIB" "$(dirname -- "$lib")" "$(dirname -- "$STL")"; do
    [[ -f $dir/$1 ]] && { echo "$dir/$1"; return; }
  done
  found=$(find "$BUILD" -name "$1" -type f | head -n1)
  [[ -n $found ]] && echo "$found"
}

jni=$OUT/jniLibs/$ABI
rm -rf -- "$OUT/jniLibs"
mkdir -p -- "$jni"
queue=("$lib")
declare -A seen=()
while ((${#queue[@]})); do
  so=${queue[0]}
  queue=("${queue[@]:1}")
  name=$(basename -- "$so")
  [[ -n ${seen[$name]:-} ]] && continue
  seen[$name]=1
  cp -- "$so" "$jni/$name"
  "$strip" --strip-unneeded "$jni/$name" # (the build's debug information stays out of the APK)
  while read -r needed; do
    system_lib "$needed" && continue
    path=$(find_lib "$needed") || true
    [[ -n $path ]] || die "$name needs $needed, found nowhere"
    queue+=("$path")
  done < <("$readelf" -d "$so" | sed -nE 's/.*\(NEEDED\).*\[(.*)\]/\1/p')
done
echo "packed: ${!seen[*]}"
# R8's keep rules: the Java classes the packed libraries reach through JNI (scripts/atrament-android-keep.py).
python3 "$ROOT/scripts/atrament-android-keep.py" rules "$jni"/*.so >"$OUT/keep.pro"
python3 "$ROOT/scripts/atrament-android-keep.py" check "$OUT/keep.pro" "$jni"/*.so || die "the keep rules miss a class"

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
export ATRAMENT_APP_BUILD=$OUT ATRAMENT_KEEP_RULES=$OUT/keep.pro
export ATRAMENT_QT_ANDROID_JAR=$QT_LIB/../jar/Qt6Android.jar
[[ -f $ATRAMENT_QT_ANDROID_JAR ]] || die "no $ATRAMENT_QT_ANDROID_JAR"
# (A fresh APK each time: debug packaging is incremental and leaves replaced libraries' bytes in it.)
rm -rf -- "$OUT/gradle/outputs" "$OUT/gradle/intermediates/apk"
$gradle --offline --console=plain --no-daemon -p "$ROOT/src/app/entry/android/apk" \
  --project-cache-dir "$OUT/gradle-cache" assembleDebug

apk=$(find "$OUT/gradle/outputs/apk" -name '*.apk' | head -n1)
[[ -f $apk ]] || die "no APK was built"
cp -- "$apk" "$BUILD/brulion-atrament.apk"
apk=$BUILD/brulion-atrament.apk
# R8's mapping (the obfuscated names of a crash's stack back to the sources'), beside the APK.
if [[ ${ATRAMENT_R8:-1} != 0 ]]; then
  mapping=$(find "$OUT/gradle/outputs/mapping" -name mapping.txt 2>/dev/null | head -n1)
  [[ -f $mapping ]] || die "no R8 mapping was written"
  cp -- "$mapping" "$BUILD/brulion-atrament-mapping.txt"
  echo "R8 mapping: $BUILD/brulion-atrament-mapping.txt"
fi
echo "APK: $apk ($(du -h -- "$apk" | cut -f1))"

if ((check)); then
  libs=$(unzip -Z1 -- "$apk" | grep '^lib/' || true)
  echo "$libs"
  if grep -E -i 'libQt6(Quick|Qml)' <<<"$libs"; then die "QtQuick or QtQml in the APK"; fi
  echo "no QtQuick or QtQml in the APK"
  if grep -E -i 'libQt6Gui' <<<"$libs" >/dev/null; then
    [[ ${ATRAMENT_M4_GATE:-} == enforce ]] && die "QtGui in the APK (M4's gate)"
    echo "QtGui in the APK: M4's gate expected to fail until the app's C++ leaves QtGui"
  fi
fi
if ((install)); then
  "$ANDROID_SDK_ROOT/platform-tools/adb" install -r "$apk"
fi
