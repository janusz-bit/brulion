#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Build and package the native Brulion Compose Multiplatform Android APK (arm64-v8a).
#
# Stages all three native shared libraries into mobile/androidApp/src/main/jniLibs/arm64-v8a/:
#   1. libbrulion_blood.so        (pure Blood core via `blood build brulion_cabi --target android-arm64`)
#   2. libbrulion_platform_ffi.so (audited Rust FFI via `cargo --target aarch64-linux-android` or $BRULION_RUST_ANDROID_LIB)
#   3. libbrulion_mobile_jni.so   (C11 hybrid JNI bridge compiled with NDK `aarch64-linux-android26-clang`)
#
# Then invokes Gradle `:androidApp:assembleRelease` (or `:androidApp:assembleDebug` with `--debug`),
# copies `brulion-native-<ver>-android-arm64-v8a.apk` into `--out`, and asserts strictly ZERO
# forbidden permissions (`RECORD_AUDIO`, `MODIFY_AUDIO_SETTINGS`, `CAMERA`, `ACCESS_NETWORK_STATE`)
# via `aapt2` or `apkanalyzer` when available.
#
# Optional signing environment variables (forwarded to mobile/androidApp/build.gradle.kts):
#   BRULION_ANDROID_KEYSTORE
#   BRULION_ANDROID_KEYSTORE_PASS
#   BRULION_ANDROID_KEY_ALIAS
#   BRULION_ANDROID_KEY_PASS
#
# Optional prebuilt library overrides:
#   BRULION_BLOOD_ANDROID_LIB     path to prebuilt arm64-v8a libbrulion_blood.so
#   BRULION_RUST_ANDROID_LIB      path to prebuilt arm64-v8a libbrulion_platform_ffi.so
#   BRULION_RUST_TARGET_DIR       Cargo target dir for Android Rust build (default: /tmp/brulion-native-android-rust)

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MOBILE_DIR="$ROOT/mobile"
BLOOD_DIR="$ROOT/blood"
RUST_DIR="$ROOT/rust"
JNILIBS_DIR="$MOBILE_DIR/androidApp/src/main/jniLibs/arm64-v8a"

OUT_DIR="$ROOT/dist-native-android"
VERSION=""
VERSION_CODE=""
APPLICATION_ID="io.github.januszbit.brulion.mobile"
BUILD_TYPE="release"

usage() {
  cat <<'EOF'
Usage: scripts/native-android-build.sh [options]

Options:
  --out DIR             Output directory for packaged APK (default: dist-native-android)
  --version VER         Version name (default: version in rust/Cargo.toml, fallback 0.56.0)
  --version-code CODE   Positive integer versionCode (default: derived from --version)
  --application-id ID   Android applicationId (default: io.github.januszbit.brulion.mobile)
  --debug               Build debug APK (:androidApp:assembleDebug) instead of release
  -h, --help            Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out)
      [[ $# -ge 2 ]] || { echo "error: --out requires a directory" >&2; exit 2; }
      OUT_DIR="$2"
      shift 2
      ;;
    --version)
      [[ $# -ge 2 ]] || { echo "error: --version requires a value" >&2; exit 2; }
      VERSION="$2"
      shift 2
      ;;
    --version-code)
      [[ $# -ge 2 ]] || { echo "error: --version-code requires a positive integer" >&2; exit 2; }
      VERSION_CODE="$2"
      shift 2
      ;;
    --application-id)
      [[ $# -ge 2 ]] || { echo "error: --application-id requires a value" >&2; exit 2; }
      APPLICATION_ID="$2"
      shift 2
      ;;
    --debug)
      BUILD_TYPE="debug"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ -z "$VERSION" ]]; then
  VERSION="$(python3 - "$RUST_DIR/Cargo.toml" <<'PY'
import re, sys
from pathlib import Path
text = Path(sys.argv[1]).read_text(encoding="utf-8")
m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.MULTILINE)
print(m.group(1) if m else "0.56.0")
PY
)"
fi

if [[ -z "$VERSION_CODE" ]]; then
  VERSION_CODE="$(python3 - "$VERSION" <<'PY'
import re, sys
parts = [int(p) for p in re.findall(r'\d+', sys.argv[1])[:3]]
while len(parts) < 3:
    parts.append(0)
code = parts[0] * 10000 + parts[1] * 100 + parts[2]
print(code if code > 0 else 1)
PY
)"
fi

if ! [[ "$VERSION_CODE" =~ ^[1-9][0-9]*$ ]]; then
  echo "error: --version-code must be a positive integer, got '$VERSION_CODE'" >&2
  exit 2
fi

export PATH="$HOME/.local/blood:$PATH"
ANDROID_SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/opt/android-sdk}}"
export ANDROID_HOME="$ANDROID_SDK"

find_ndk_clang() {
  local candidates=()
  if [[ -n "${NDK_HOME:-}" ]]; then candidates+=("$NDK_HOME"); fi
  if [[ -n "${ANDROID_NDK_HOME:-}" ]]; then candidates+=("$ANDROID_NDK_HOME"); fi
  if [[ -n "${ANDROID_NDK_LATEST_HOME:-}" ]]; then candidates+=("$ANDROID_NDK_LATEST_HOME"); fi
  if [[ -d "$ANDROID_SDK/ndk" ]]; then
    while IFS= read -r dir; do
      candidates+=("$dir")
    done < <(find "$ANDROID_SDK/ndk" -mindepth 1 -maxdepth 1 -type d | sort -r)
  fi

  local ndk
  for ndk in "${candidates[@]}"; do
    for host in linux-x86_64 linux-arm64 darwin-arm64 darwin-x86_64; do
      local clang_bin="$ndk/toolchains/llvm/prebuilt/$host/bin/aarch64-linux-android26-clang"
      if [[ -x "$clang_bin" ]]; then
        printf '%s\n' "$clang_bin"
        return 0
      fi
    done
  done
  return 1
}

NDK_CLANG="$(find_ndk_clang || true)"
if [[ -z "$NDK_CLANG" ]]; then
  echo "error: Android NDK aarch64-linux-android26-clang not found (set NDK_HOME / ANDROID_NDK_HOME)." >&2
  exit 1
fi
NDK_BIN="$(dirname "$NDK_CLANG")"

mkdir -p "$JNILIBS_DIR" "$OUT_DIR"

echo "==> 1. Building/staging libbrulion_blood.so (arm64-v8a)..."
if [[ -n "${BRULION_BLOOD_ANDROID_LIB:-}" ]]; then
  [[ -f "$BRULION_BLOOD_ANDROID_LIB" ]] || { echo "error: BRULION_BLOOD_ANDROID_LIB not found: $BRULION_BLOOD_ANDROID_LIB" >&2; exit 1; }
  cp "$BRULION_BLOOD_ANDROID_LIB" "$JNILIBS_DIR/libbrulion_blood.so"
else
  command -v blood >/dev/null 2>&1 || { echo "error: blood compiler not found in PATH" >&2; exit 1; }
  (
    cd "$BLOOD_DIR"
    blood build brulion_cabi --target android-arm64 --emit cdylib --opt=2 \
      -o "$JNILIBS_DIR/libbrulion_blood.so"
  )
fi

echo "==> 2. Building/staging libbrulion_platform_ffi.so (aarch64-linux-android)..."
if [[ -n "${BRULION_RUST_ANDROID_LIB:-}" ]]; then
  [[ -f "$BRULION_RUST_ANDROID_LIB" ]] || { echo "error: BRULION_RUST_ANDROID_LIB not found: $BRULION_RUST_ANDROID_LIB" >&2; exit 1; }
  cp "$BRULION_RUST_ANDROID_LIB" "$JNILIBS_DIR/libbrulion_platform_ffi.so"
else
  command -v cargo >/dev/null 2>&1 || { echo "error: cargo not found in PATH" >&2; exit 1; }
  RUST_TARGET_DIR="${BRULION_RUST_TARGET_DIR:-/tmp/brulion-native-android-rust}"
  (
    cd "$RUST_DIR"
    export CC_aarch64_linux_android="$NDK_CLANG"
    export CXX_aarch64_linux_android="${NDK_CLANG}++"
    export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
    export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_CLANG"
    cargo build --release --locked --target aarch64-linux-android \
      -p brulion-platform-ffi --target-dir "$RUST_TARGET_DIR"
  )
  cp "$RUST_TARGET_DIR/aarch64-linux-android/release/libbrulion_platform_ffi.so" \
    "$JNILIBS_DIR/libbrulion_platform_ffi.so"
fi

echo "==> 3. Compiling libbrulion_mobile_jni.so with Android NDK clang..."
"$NDK_CLANG" -shared -fPIC -std=c11 -Wall -Wextra -Werror -Wpedantic -O2 \
  -I"$ROOT/contracts" \
  "$MOBILE_DIR/jni/brulion_mobile_jni.c" \
  -L"$JNILIBS_DIR" -Wl,-rpath,'$ORIGIN' -Wl,-z,max-page-size=16384 \
  -lbrulion_blood -lbrulion_platform_ffi \
  -o "$JNILIBS_DIR/libbrulion_mobile_jni.so"

echo "==> Staged arm64-v8a native libraries:"
ls -lh "$JNILIBS_DIR/"*.so

GRADLE_TASK=":androidApp:assembleRelease"
APK_GLOB="$MOBILE_DIR/androidApp/build/outputs/apk/release"
if [[ "$BUILD_TYPE" == "debug" ]]; then
  GRADLE_TASK=":androidApp:assembleDebug"
  APK_GLOB="$MOBILE_DIR/androidApp/build/outputs/apk/debug"
fi

GRADLE_CMD="gradle"
if [[ -x "$MOBILE_DIR/gradlew" ]]; then
  GRADLE_CMD="$MOBILE_DIR/gradlew"
fi

echo "==> 4. Running $GRADLE_CMD $GRADLE_TASK (v$VERSION / code $VERSION_CODE / $APPLICATION_ID)..."
(
  cd "$MOBILE_DIR"
  "$GRADLE_CMD" --no-daemon "$GRADLE_TASK" \
    -PbrulionVersionName="$VERSION" \
    -PbrulionVersionCode="$VERSION_CODE" \
    -PbrulionApplicationId="$APPLICATION_ID" \
    -PbrulionAbiFilters=arm64-v8a
)

BUILT_APK=""
for candidate in \
  "$APK_GLOB/androidApp-${BUILD_TYPE}.apk" \
  "$APK_GLOB/androidApp-${BUILD_TYPE}-unsigned.apk"; do
  if [[ -f "$candidate" ]]; then
    BUILT_APK="$candidate"
    break
  fi
done
if [[ -z "$BUILT_APK" ]]; then
  BUILT_APK="$(find "$APK_GLOB" -maxdepth 1 -name '*.apk' | head -n 1 || true)"
fi
if [[ -z "$BUILT_APK" || ! -f "$BUILT_APK" ]]; then
  echo "error: Gradle succeeded but no APK found under $APK_GLOB" >&2
  exit 1
fi

DEST_APK="$OUT_DIR/brulion-native-${VERSION}-android-arm64-v8a.apk"
cp "$BUILT_APK" "$DEST_APK"
echo "==> Packaged APK: $DEST_APK"

FORBIDDEN_PERMS=(
  "android.permission.RECORD_AUDIO"
  "android.permission.MODIFY_AUDIO_SETTINGS"
  "android.permission.CAMERA"
  "android.permission.ACCESS_NETWORK_STATE"
)

find_aapt2() {
  if command -v aapt2 >/dev/null 2>&1; then
    command -v aapt2
    return 0
  fi
  if [[ -d "$ANDROID_SDK/build-tools" ]]; then
    find "$ANDROID_SDK/build-tools" -name aapt2 -type f 2>/dev/null | sort -r | head -n 1
    return 0
  fi
  return 1
}

echo "==> 5. Auditing APK permissions (strict zero forbidden permissions)..."
PERMS_OUT=""
AAPT2_BIN="$(find_aapt2 || true)"
if [[ -n "$AAPT2_BIN" && -x "$AAPT2_BIN" ]]; then
  PERMS_OUT="$("$AAPT2_BIN" dump permissions "$DEST_APK")"
elif command -v apkanalyzer >/dev/null 2>&1; then
  PERMS_OUT="$(apkanalyzer manifest permissions "$DEST_APK")"
else
  echo "warning: neither aapt2 nor apkanalyzer available; skipping APK binary permission check" >&2
fi

if [[ -n "$PERMS_OUT" ]]; then
  echo "$PERMS_OUT"
  for perm in "${FORBIDDEN_PERMS[@]}"; do
    if grep -qF "$perm" <<<"$PERMS_OUT"; then
      echo "error: FORBIDDEN permission found in $DEST_APK: $perm" >&2
      exit 1
    fi
  done
  echo "==> Permission audit PASSED: zero forbidden permissions in $DEST_APK"
fi
