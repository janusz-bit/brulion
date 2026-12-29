#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
MOBILE_DIR="$ROOT/mobile"
BLOOD_DIR="$ROOT/blood"
JNI_BUILD="$MOBILE_DIR/jni/build"
RUST_DIR="$ROOT/rust"

export PATH="$HOME/.local/blood:$PATH"
export ANDROID_HOME="${ANDROID_HOME:-/opt/android-sdk}"

mkdir -p "$JNI_BUILD"

echo "==> 1. Locating or building libbrulion_blood.so (pure Blood 217-RPC core)..."
if [[ -n "${BRULION_BLOOD_SO:-}" && -f "$BRULION_BLOOD_SO" ]]; then
  echo "Using prebuilt $BRULION_BLOOD_SO"
  cp "$BRULION_BLOOD_SO" "$JNI_BUILD/libbrulion_blood.so"
elif [[ -f "/tmp/brulion-n3-host-blood/libbrulion_blood.so" ]]; then
  echo "Using existing /tmp/brulion-n3-host-blood/libbrulion_blood.so"
  cp "/tmp/brulion-n3-host-blood/libbrulion_blood.so" "$JNI_BUILD/libbrulion_blood.so"
else
  (
    cd "$BLOOD_DIR"
    blood build brulion_cabi --emit cdylib --opt=2 \
      --emit-header "$JNI_BUILD/brulion_blood_ffi.h" \
      -o "$JNI_BUILD/libbrulion_blood.so"
  )
fi

echo "==> 2. Locating or building audited Rust libbrulion_platform_ffi.so..."
if [[ -f "$JNI_BUILD/libbrulion_platform_ffi.so" ]]; then
  echo "Using existing $JNI_BUILD/libbrulion_platform_ffi.so"
elif [[ -f "/tmp/brulion-libs/libbrulion_platform_ffi.so" ]]; then
  cp "/tmp/brulion-libs/libbrulion_platform_ffi.so" "$JNI_BUILD/libbrulion_platform_ffi.so"
elif [[ -f "$RUST_DIR/target/release/libbrulion_platform_ffi.so" ]]; then
  cp "$RUST_DIR/target/release/libbrulion_platform_ffi.so" "$JNI_BUILD/libbrulion_platform_ffi.so"
else
  (cd "$RUST_DIR" && cargo build --release -p brulion-platform-ffi)
  cp "$RUST_DIR/target/release/libbrulion_platform_ffi.so" "$JNI_BUILD/libbrulion_platform_ffi.so"
fi

echo "==> 3. Compiling hybrid C11 JNI library libbrulion_mobile_jni.so (-Wall -Wextra -Werror -Wpedantic)..."
JNI_INCLUDE="$(dirname "$(find /usr/lib/jvm -name jni.h 2>/dev/null | head -n 1)")"
gcc -shared -fPIC -std=c11 -Wall -Wextra -Werror -Wpedantic \
  -I"$JNI_INCLUDE" -I"$JNI_INCLUDE/linux" \
  -I"$ROOT/contracts" \
  "$MOBILE_DIR/jni/brulion_mobile_jni.c" \
  -L"$JNI_BUILD" -Wl,-rpath,'$ORIGIN' \
  -lbrulion_blood -lbrulion_platform_ffi \
  -o "$JNI_BUILD/libbrulion_mobile_jni.so"

echo "==> 4. Running Compose Multiplatform JNI/E2EE integration tests + Phone/Tablet PNG renders + androidTest compile check..."
(
  cd "$MOBILE_DIR"
  gradle --no-daemon :shared:desktopTest :androidApp:testDebugUnitTest :androidApp:compileDebugKotlin :androidApp:compileDebugAndroidTestKotlin
)

echo "==> Rendered Phone & Tablet screenshots:"
ls -lh "$MOBILE_DIR/build/screenshots/"*.png
echo "==> ALL MOBILE COMPOSE MULTIPLATFORM CHECKS PASSED!"
