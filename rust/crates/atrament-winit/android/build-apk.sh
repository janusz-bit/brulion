#!/usr/bin/env bash
# The Rust gallery as an APK (examples/android_gallery.rs on winit's NativeActivity backend), no
# Gradle: the library cross-built with the NDK's clang (r27c, the repo's Android NDK under
# $ATRAMENT_ANDROID_SDK, default ~/.cache/brulion-android-sdk — the emulator scripts'), the
# activity's Java (java/: AtramentActivity, a NativeActivity with the input method's view and the
# services; plain android.*, no AndroidX) compiled by javac and dexed by d8, the manifest linked by
# aapt2, the library and classes.dex added, zip-aligned for 16 KB pages, signed with a debug key
# (made once, kept beside the build). Debuggable (run-as reads the check's report). Beside it the
# check's test input method (testime/), a small APK of Java alone.
#   rust/crates/atrament-winit/android/build-apk.sh [x86_64|arm64-v8a]   → rust/target-cross/apk/
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
rust=$(cd "$here/../../.." && pwd)
abi=${1:-x86_64}
case $abi in
    x86_64) target=x86_64-linux-android ;;
    arm64-v8a) target=aarch64-linux-android ;;
    *) echo "unknown ABI $abi" >&2; exit 1 ;;
esac
sdk=${ATRAMENT_ANDROID_SDK:-$HOME/.cache/brulion-android-sdk}
ndk=$sdk/ndk/27.2.12479018
tools=$sdk/build-tools/36.0.0
platform=$sdk/platforms/android-36/android.jar
[[ -f $platform && -x $tools/aapt2 && -d $ndk ]] || { echo "the Android SDK (build-tools 36, android-36, NDK r27c) not at $sdk" >&2; exit 1; }
toolchain=${ATRAMENT_TOOLCHAIN:-}
if [ -z "$toolchain" ]; then
    "$here/../web/build-web.sh" >/dev/null 2>&1 || true # (writes the toolchain's flake)
    toolchain=$(nix build "path:$rust/target-cross/toolchain" --no-link --print-out-paths)
fi
bin=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
clang=$bin/${target}28-clang
upper=$(echo "$target" | tr 'a-z-' 'A-Z_')
export PATH="$toolchain/bin:$PATH" CARGO_TARGET_DIR=$rust/target-cross
export "CARGO_TARGET_${upper}_LINKER=$clang" "CC_${target//-/_}=$clang" "AR_${target//-/_}=$bin/llvm-ar"
(cd "$rust/atrament" && cargo build -q --release -p atrament-winit --example android_gallery --target "$target")
lib=$rust/target-cross/$target/release/examples/libandroid_gallery.so
out=$rust/target-cross/apk
rm -rf "$out/stage" "$out/ime"
mkdir -p "$out/stage/lib/$abi" "$out/ime"
"$bin/llvm-strip" -o "$out/stage/lib/$abi/libandroid_gallery.so" "$lib"
rm -f "$out/unaligned.apk" "$out/ime-unaligned.apk"
"$tools/aapt2" link -o "$out/unaligned.apk" --manifest "$here/AndroidManifest.xml" -I "$platform" \
    --min-sdk-version 28 --target-sdk-version 36 --debug-mode
"$tools/aapt2" compile -o "$out/ime/res.zip" --dir "$here/testime/res"
"$tools/aapt2" link -o "$out/ime-unaligned.apk" --manifest "$here/testime/AndroidManifest.xml" \
    -I "$platform" --min-sdk-version 28 --target-sdk-version 36 --debug-mode "$out/ime/res.zip"
key=$out/debug.keystore
# Java: compiled against android.jar, dexed (lambdas desugared for API 28), then each APK
# completed, aligned and signed.
nix shell nixpkgs#jdk21_headless nixpkgs#python3 -c bash -euo pipefail -c '
    here=$1 tools=$2 out=$3 abi=$4 platform=$5 key=$6
    dex() { # <java dir> <dex dir>
        rm -rf "$2/classes" && mkdir -p "$2/classes"
        javac -nowarn -Xlint:-options -source 8 -target 8 -bootclasspath "$platform" -encoding UTF-8 \
            -d "$2/classes" $(find "$1" -name "*.java")
        bash "$tools/d8" --release --min-api 28 --lib "$platform" --output "$2" $(find "$2/classes" -name "*.class")
    }
    dex "$here/java" "$out/stage"
    dex "$here/testime/java" "$out/ime"
    add() { # <apk> <dir> <files…>
        local apk=$1 dir=$2; shift 2
        (cd "$dir" && python3 -I -c "
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], \"a\", zipfile.ZIP_DEFLATED) as z:
    for f in sys.argv[2:]:
        z.write(f, f)
" "$apk" "$@")
    }
    add "$out/unaligned.apk" "$out/stage" classes.dex "lib/$abi/libandroid_gallery.so"
    add "$out/ime-unaligned.apk" "$out/ime" classes.dex
    [[ -f $key ]] || keytool -genkeypair -keystore "$key" -storepass android -keypass android \
        -alias debug -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Atrament debug" >/dev/null 2>&1
    sign() { # <unaligned> <signed>
        "$tools/zipalign" -P 16 -f 4 "$1" "$out/aligned.apk"
        bash "$tools/apksigner" sign --ks "$key" --ks-pass pass:android --key-pass pass:android \
            --out "$2" "$out/aligned.apk"
        rm -f "$out/aligned.apk"
    }
    sign "$out/unaligned.apk" "$out/atrament-gallery-$abi.apk"
    sign "$out/ime-unaligned.apk" "$out/atrament-test-ime.apk"
' _ "$here" "$tools" "$out" "$abi" "$platform" "$key"
rm -f "$out/unaligned.apk" "$out/ime-unaligned.apk" "$out"/*.idsig
echo "$out/atrament-gallery-$abi.apk: $(du -h "$out/atrament-gallery-$abi.apk" | cut -f1)"
echo "$out/atrament-test-ime.apk: $(du -h "$out/atrament-test-ime.apk" | cut -f1)"
