#!/usr/bin/env bash
# The Rust gallery as an APK (examples/android_gallery.rs on winit's NativeActivity backend), no
# Gradle: the library cross-built with the NDK's clang (r27c, the repo's Android NDK under
# $ATRAMENT_ANDROID_SDK, default ~/.cache/brulion-android-sdk — the emulator scripts'), the manifest linked by aapt2, the
# library added, zip-aligned for 16 KB pages, signed with a debug key (made once, kept beside the
# build). Debuggable (run-as reads the check's report).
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
mkdir -p "$out/stage/lib/$abi"
"$bin/llvm-strip" -o "$out/stage/lib/$abi/libandroid_gallery.so" "$lib"
rm -f "$out/unaligned.apk"
"$tools/aapt2" link -o "$out/unaligned.apk" --manifest "$here/AndroidManifest.xml" -I "$platform" \
    --min-sdk-version 28 --target-sdk-version 36 --debug-mode
(cd "$out/stage" && python3 -I -c '
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "a", zipfile.ZIP_DEFLATED) as z:
    z.write(sys.argv[2], sys.argv[2])
' "$out/unaligned.apk" "lib/$abi/libandroid_gallery.so")
"$tools/zipalign" -P 16 -f 4 "$out/unaligned.apk" "$out/aligned.apk"
key=$out/debug.keystore
nix shell nixpkgs#jdk21_headless -c bash -euo pipefail -c '
    key=$1 tools=$2 out=$3 abi=$4
    [[ -f $key ]] || keytool -genkeypair -keystore "$key" -storepass android -keypass android \
        -alias debug -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Atrament debug" >/dev/null 2>&1
    bash "$tools/apksigner" sign --ks "$key" --ks-pass pass:android --key-pass pass:android \
        --out "$out/atrament-gallery-$abi.apk" "$out/aligned.apk"
' _ "$key" "$tools" "$out" "$abi"
rm -f "$out/unaligned.apk" "$out/aligned.apk" "$out"/*.idsig
echo "$out/atrament-gallery-$abi.apk: $(du -h "$out/atrament-gallery-$abi.apk" | cut -f1)"
