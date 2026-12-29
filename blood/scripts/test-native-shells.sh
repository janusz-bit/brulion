#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BLOOD_DIR="$ROOT/blood"
BUILD_DIR="$BLOOD_DIR/cabi/build"
SHELLS_DIR="$BLOOD_DIR/native-shells"

export PATH="$HOME/.local/blood:$PATH"

if ! command -v blood >/dev/null 2>&1; then
  echo "error: blood compiler not found on PATH" >&2
  exit 1
fi

cleanup() {
  rm -rf "$BUILD_DIR" \
    "$SHELLS_DIR/linux-gtk4/build-test" \
    "$SHELLS_DIR/android-compose/build-jni-test" \
    "$SHELLS_DIR/windows-winui3/tests/bin" \
    "$SHELLS_DIR/windows-winui3/tests/obj"
}
trap cleanup EXIT

mkdir -p "$BUILD_DIR"

if [[ -n "${BRULION_BLOOD_SO:-}" && -f "$BRULION_BLOOD_SO" ]]; then
  echo "==> 1. Reusing prebuilt libbrulion_blood.so from $BRULION_BLOOD_SO..."
  cp "$BRULION_BLOOD_SO" "$BUILD_DIR/libbrulion_blood.so"
else
  echo "==> 1. Building libbrulion_blood.so (cdylib) + header..."
  (cd "$BLOOD_DIR" && blood build brulion_cabi --emit cdylib --opt=2 \
    --emit-header "$BLOOD_DIR/cabi/brulion_blood_ffi.h" \
    -o "$BUILD_DIR/libbrulion_blood.so")
fi
ls -lh "$BUILD_DIR/libbrulion_blood.so"

echo "==> 2. Linux GTK4 C11 controller (clang -std=c11 -Wall -Wextra -Werror -Wpedantic)..."
GTK_OUT="$SHELLS_DIR/linux-gtk4/build-test"
mkdir -p "$GTK_OUT"
clang -std=c11 -Wall -Wextra -Werror -Wpedantic \
  -I"$BLOOD_DIR/cabi" \
  -I"$SHELLS_DIR/linux-gtk4/src" \
  "$SHELLS_DIR/linux-gtk4/src/brulion_gtk_controller.c" \
  "$SHELLS_DIR/linux-gtk4/tests/test_gtk_controller.c" \
  -L"$BUILD_DIR" -Wl,-rpath,"$BUILD_DIR" -lbrulion_blood -lm -lpthread \
  -o "$GTK_OUT/test_gtk_controller"
"$GTK_OUT/test_gtk_controller"

echo "==> 3. Apple SwiftUI C11 FFI header verification..."
clang -std=c11 -Wall -Wextra -Werror -Wpedantic -fsyntax-only -x c \
  "$SHELLS_DIR/apple-swiftui/Sources/CBrulionFFI/brulion_blood_ffi.h"
echo "PASS: apple-swiftui C11 header syntax check (0 warnings, 0 errors)"

echo "==> 4. Android Compose JNI bridge (javac 21 + gcc -shared -Werror + live java)..."
JNI_INCLUDE="$(dirname "$(find /usr/lib/jvm -name jni.h 2>/dev/null | head -n 1)")"
JNI_OUT="$SHELLS_DIR/android-compose/build-jni-test"
mkdir -p "$JNI_OUT/classes"
javac -d "$JNI_OUT/classes" \
  "$SHELLS_DIR/android-compose/src/main/java/io/github/januszbit/brulion/BrulionJniBridge.java"
gcc -shared -fPIC -std=c11 -Wall -Wextra -Werror -Wpedantic \
  -I"$JNI_INCLUDE" -I"$JNI_INCLUDE/linux" \
  -I"$BLOOD_DIR/cabi" \
  "$SHELLS_DIR/android-compose/src/main/jni/brulion_jni.c" \
  -L"$BUILD_DIR" -Wl,-rpath,"$BUILD_DIR" -lbrulion_blood \
  -o "$JNI_OUT/libbrulion_jni.so"
LD_LIBRARY_PATH="$BUILD_DIR:$JNI_OUT${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  java -Djava.library.path="$JNI_OUT:$BUILD_DIR" -cp "$JNI_OUT/classes" \
  io.github.januszbit.brulion.BrulionJniBridge

echo "==> 5. Windows WinUI 3 .NET 10 P/Invoke bridge (dotnet build + live dotnet run)..."
dotnet build "$SHELLS_DIR/windows-winui3/tests/Brulion.Shell.Tests.csproj" -c Release --nologo
LD_LIBRARY_PATH="$BUILD_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  dotnet run --project "$SHELLS_DIR/windows-winui3/tests/Brulion.Shell.Tests.csproj" -c Release --no-build

echo "==> ALL 4 NATIVE PLATFORM SHELL VERIFICATIONS PASSED LIVE!"
