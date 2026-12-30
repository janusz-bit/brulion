#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Build and package the native Brulion Compose Multiplatform Android APK (arm64-v8a).
#
# Blood v0.0.28 supports ONLY `android-arm64` (`arm64-v8a`) on Android; unsupported ABIs
# (including `x86_64` / `android-x86_64` / `armeabi-v7a`) fail explicitly instead of stubbing.
#
# Stages the native shared libraries into mobile/androidApp/src/main/jniLibs/arm64-v8a/:
#   1. libbrulion_blood.so        (pure Blood core via `blood build brulion_cabi --target android-arm64`)
#   2. libbrulion_platform_ffi.so (audited Rust FFI via `cargo --target aarch64-linux-android` or $BRULION_RUST_ANDROID_LIB)
#   3. libbrulion_mobile_jni.so   (C11 hybrid JNI bridge compiled with NDK `aarch64-linux-android26-clang`)
#   4. libc++_shared.so           (copied from NDK sysroot whenever any staged .so requires it in DT_NEEDED)
#
# Then audits mobile/androidApp/src/main/AndroidManifest.xml, invokes Gradle `:androidApp:assembleRelease`
# (or `:androidApp:assembleDebug` with `--debug`), copies `brulion-native-<ver>-android-arm64-v8a.apk`
# into `--out`, fails closed unless `aapt2` or `apkanalyzer` verifies strictly ZERO forbidden
# permissions (`RECORD_AUDIO`, `MODIFY_AUDIO_SETTINGS`, `CAMERA`, `ACCESS_NETWORK_STATE`) and
# matching `--application-id`, and audits every `lib/<abi>/*.so` inside the APK so every `DT_NEEDED`
# resolves to a sibling `.so` or an Android public NDK system library.
#
# Note: Blood v0.0.28 requires an Android NDK providing clang, ld.lld, sysroot/usr/include, and
# API 28+ crtbegin_so.o (e.g. NDK 27.2.12479018 used in CI).
#
# Optional signing environment variables (forwarded to mobile/androidApp/build.gradle.kts):
#   BRULION_ANDROID_KEYSTORE
#   BRULION_ANDROID_KEYSTORE_PASS
#   BRULION_ANDROID_KEY_ALIAS
#   BRULION_ANDROID_KEY_PASS
#
# Optional prebuilt library and tool overrides:
#   BRULION_BLOOD_ANDROID_LIB     path to prebuilt arm64-v8a libbrulion_blood.so
#   BRULION_RUST_ANDROID_LIB      path to prebuilt arm64-v8a libbrulion_platform_ffi.so
#   BRULION_RUST_TARGET_DIR       Cargo target dir for Android Rust build (default: /tmp/brulion-native-android-rust)
#   READELF                       override path to readelf / llvm-readelf for ELF auditing
#   AAPT2                         override path to aapt2 for APK permission/package auditing
#   APKANALYZER                   override path to apkanalyzer for APK permission auditing

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MOBILE_DIR="$ROOT/mobile"
BLOOD_DIR="$ROOT/blood"
RUST_DIR="$ROOT/rust"

ABI="arm64-v8a"
BLOOD_TARGET="android-arm64"
RUST_TARGET="aarch64-linux-android"
JNILIBS_DIR="$MOBILE_DIR/androidApp/src/main/jniLibs/$ABI"

OUT_DIR="$ROOT/dist-native-android"
VERSION=""
VERSION_CODE=""
APPLICATION_ID="io.github.januszbit.brulion.mobile"
APPLICATION_ID_EXPLICIT=0
BUILD_TYPE="release"
AUDIT_APK=""
AUDIT_MANIFEST=""
AUDIT_APK_PERMISSIONS=""
PRINT_BUILD_PLAN=0

FORBIDDEN_PERMS=(
  "android.permission.RECORD_AUDIO"
  "android.permission.MODIFY_AUDIO_SETTINGS"
  "android.permission.CAMERA"
  "android.permission.ACCESS_NETWORK_STATE"
)

usage() {
  cat <<'EOF'
Usage: scripts/native-android-build.sh [options]

Options:
  --abi ABI                     Android ABI (only arm64-v8a supported by Blood v0.0.28 android-arm64)
  --out DIR                     Output directory for packaged APK (default: dist-native-android)
  --version VER                 Version name X.Y.Z (default: version in rust/Cargo.toml, fallback 0.58.0)
  --version-code CODE           Positive integer versionCode (default: canonical per-ABI F-Droid formula)
  --application-id ID           Android applicationId (default: io.github.januszbit.brulion.mobile;
                                use io.github.januszbit.brulion for F-Droid cutover)
  --debug                       Build debug APK (:androidApp:assembleDebug) instead of release
  --print-build-plan            Validate flags and print deterministic build plan without compiling
  --audit-manifest XML          Audit an AndroidManifest.xml for strictly zero forbidden permissions
  --audit-apk-permissions APK   Audit an APK's binary permissions (and --application-id if supplied)
  --audit-apk APK               Run only the ELF DT_NEEDED closure audit on an existing APK and exit
  -h, --help                    Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --abi)
      [[ $# -ge 2 ]] || { echo "error: --abi requires a value" >&2; exit 2; }
      ABI="$2"
      shift 2
      ;;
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
      APPLICATION_ID_EXPLICIT=1
      shift 2
      ;;
    --debug)
      BUILD_TYPE="debug"
      shift
      ;;
    --print-build-plan)
      PRINT_BUILD_PLAN=1
      shift
      ;;
    --audit-manifest)
      [[ $# -ge 2 ]] || { echo "error: --audit-manifest requires an XML path" >&2; exit 2; }
      AUDIT_MANIFEST="$2"
      shift 2
      ;;
    --audit-apk-permissions)
      [[ $# -ge 2 ]] || { echo "error: --audit-apk-permissions requires an APK path" >&2; exit 2; }
      AUDIT_APK_PERMISSIONS="$2"
      shift 2
      ;;
    --audit-apk)
      [[ $# -ge 2 ]] || { echo "error: --audit-apk requires an APK path" >&2; exit 2; }
      AUDIT_APK="$2"
      shift 2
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

# Enforce honest ABI support verified directly against Blood v0.0.28.
case "$ABI" in
  arm64-v8a)
    BLOOD_TARGET="android-arm64"
    RUST_TARGET="aarch64-linux-android"
    JNILIBS_DIR="$MOBILE_DIR/androidApp/src/main/jniLibs/arm64-v8a"
    ;;
  *)
    echo "error: unsupported --abi '$ABI'. Blood v0.0.28 supports only 'android-arm64' (Android ABI 'arm64-v8a')." >&2
    exit 2
    ;;
esac

if ! [[ "$APPLICATION_ID" =~ ^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$ ]]; then
  echo "error: invalid --application-id '$APPLICATION_ID' (must be a valid Java/Android package name)" >&2
  exit 2
fi

find_readelf() {
  if [[ -n "${READELF:-}" ]]; then
    if [[ -x "$READELF" ]]; then
      printf '%s\n' "$READELF"
      return 0
    fi
    if command -v "$READELF" >/dev/null 2>&1; then
      command -v "$READELF"
      return 0
    fi
    echo "error: READELF=$READELF is not executable or not found" >&2
    return 1
  fi
  if [[ -n "${NDK_BIN:-}" && -x "$NDK_BIN/llvm-readelf" ]]; then
    printf '%s\n' "$NDK_BIN/llvm-readelf"
    return 0
  fi
  if command -v llvm-readelf >/dev/null 2>&1; then
    command -v llvm-readelf
    return 0
  fi
  if command -v readelf >/dev/null 2>&1; then
    command -v readelf
    return 0
  fi
  echo "error: neither llvm-readelf nor readelf found (required for ELF DT_NEEDED audit)" >&2
  return 1
}

audit_apk_elf_deps() {
  local apk_path="$1"
  [[ -f "$apk_path" ]] || { echo "error: APK not found: $apk_path" >&2; return 1; }
  local readelf_bin
  readelf_bin="$(find_readelf)" || return 1

  python3 - "$apk_path" "$readelf_bin" <<'PY'
import os
import re
import subprocess
import sys
import tempfile
import zipfile

apk_path, readelf_bin = sys.argv[1], sys.argv[2]

# Documented Android NDK public system libraries (API >= 26).
# Deliberately excludes libc++_shared.so (which MUST be bundled in lib/<abi>/ if needed).
ANDROID_PUBLIC_SYSTEM_LIBS = frozenset({
    "libc.so",
    "libm.so",
    "libdl.so",
    "liblog.so",
    "libandroid.so",
    "libz.so",
    "libGLESv1_CM.so",
    "libGLESv2.so",
    "libGLESv3.so",
    "libEGL.so",
    "libjnigraphics.so",
    "libOpenSLES.so",
    "libOpenMAXAL.so",
    "libaaudio.so",
    "libamidi.so",
    "libbinder_ndk.so",
    "libcamera2ndk.so",
    "libmediandk.so",
    "libnativewindow.so",
    "libsync.so",
    "libvulkan.so",
    "libneuralnetworks.so",
})

NEEDED_RE = re.compile(r"\(NEEDED\)\s+Shared library:\s+\[([^\]]*)\]")
LIB_ENTRY_RE = re.compile(r"^lib/([^/]+)/([^/]+\.so)$")
LOAD_RE = re.compile(r"^\s*LOAD\s+")

try:
    zf = zipfile.ZipFile(apk_path, "r")
except (OSError, zipfile.BadZipFile) as exc:
    print(f"error: failed to open APK as ZIP ({apk_path}): {exc}", file=sys.stderr)
    sys.exit(1)

with zf:
    by_abi: dict[str, list[tuple[str, str]]] = {}
    for info in zf.infolist():
        if info.is_dir():
            continue
        m = LIB_ENTRY_RE.match(info.filename)
        if m:
            abi, name = m.group(1), m.group(2)
            by_abi.setdefault(abi, []).append((name, info.filename))

    if not by_abi:
        print(f"error: APK contains no lib/<abi>/*.so native libraries: {apk_path}", file=sys.stderr)
        sys.exit(1)

    errors: list[str] = []
    total_libs = 0

    with tempfile.TemporaryDirectory(prefix="brulion-apk-audit-") as tmpdir:
        for abi in sorted(by_abi):
            entries = sorted(by_abi[abi])
            siblings = {name for name, _ in entries}
            for name, arcname in entries:
                total_libs += 1
                extracted = os.path.join(tmpdir, f"{abi}__{name}")
                with open(extracted, "wb") as out:
                    out.write(zf.read(arcname))

                proc = subprocess.run(
                    [readelf_bin, "-d", extracted],
                    capture_output=True,
                    text=True,
                )
                if proc.returncode != 0:
                    detail = (proc.stderr or proc.stdout).strip()
                    errors.append(f"{arcname}: {readelf_bin} -d failed: {detail}")
                    continue

                needed_list = NEEDED_RE.findall(proc.stdout)
                for needed in needed_list:
                    if not needed:
                        errors.append(f"{arcname}: empty DT_NEEDED entry")
                    elif "/" in needed:
                        errors.append(
                            f"{arcname}: DT_NEEDED contains build path separator '/': [{needed}]"
                        )
                    elif needed not in siblings and needed not in ANDROID_PUBLIC_SYSTEM_LIBS:
                        errors.append(
                            f"{arcname}: unresolved DT_NEEDED [{needed}] "
                            f"(missing from lib/{abi}/ and not an Android public NDK system library)"
                        )

                # Log PT_LOAD segment alignment (16 KB = 0x4000 recommended/required for Android 15+).
                seg_proc = subprocess.run(
                    [readelf_bin, "-l", "-W", extracted],
                    capture_output=True,
                    text=True,
                )
                if seg_proc.returncode == 0:
                    aligns = []
                    for line in seg_proc.stdout.splitlines():
                        if LOAD_RE.match(line):
                            toks = line.split()
                            if toks:
                                try:
                                    aligns.append(int(toks[-1], 0))
                                except ValueError:
                                    pass
                    if aligns:
                        min_align = min(aligns)
                        status = "16 KB OK" if min_align >= 0x4000 else "below 16 KB"
                        print(f"    {arcname}: needed={needed_list}, min PT_LOAD align=0x{min_align:x} ({status})")
                    else:
                        print(f"    {arcname}: needed={needed_list}")
                else:
                    print(f"    {arcname}: needed={needed_list}")

    if errors:
        print(f"error: ELF DT_NEEDED closure audit FAILED for {apk_path}:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        sys.exit(1)

    abis = ", ".join(sorted(by_abi))
    print(f"==> ELF DT_NEEDED closure audit PASSED: {total_libs} librar(ies) across ABI(s) [{abis}] in {apk_path}")
PY
}

audit_manifest_xml() {
  local manifest_path="$1"
  [[ -f "$manifest_path" ]] || { echo "error: manifest not found: $manifest_path" >&2; return 1; }
  python3 - "$manifest_path" "${FORBIDDEN_PERMS[@]}" <<'PY'
import sys
import xml.etree.ElementTree as ET

manifest_path = sys.argv[1]
forbidden = set(sys.argv[2:])
ANDROID_NS = "{http://schemas.android.com/apk/res/android}"
PERM_TAGS = {"uses-permission", "uses-permission-sdk-23", "uses-permission-sdk-m"}

try:
    tree = ET.parse(manifest_path)
except ET.ParseError as exc:
    print(f"error: malformed AndroidManifest.xml ({manifest_path}): {exc}", file=sys.stderr)
    sys.exit(1)

root = tree.getroot()
found_forbidden: list[str] = []
declared: list[str] = []

for elem in root.iter():
    local = elem.tag.split("}", 1)[-1]
    if local in PERM_TAGS:
        name = elem.attrib.get(f"{ANDROID_NS}name") or elem.attrib.get("name") or ""
        if name:
            declared.append(name)
            if name in forbidden:
                found_forbidden.append(f"<{local} android:name=\"{name}\">")

if found_forbidden:
    print(f"error: FORBIDDEN permission(s) declared in {manifest_path}:", file=sys.stderr)
    for item in found_forbidden:
        print(f"  - {item}", file=sys.stderr)
    sys.exit(1)

print(f"==> Manifest permission audit PASSED: {manifest_path} (declared={declared})")
PY
}

find_aapt2() {
  if [[ -n "${AAPT2:-}" ]]; then
    if [[ -x "$AAPT2" ]]; then
      printf '%s\n' "$AAPT2"
      return 0
    fi
    return 1
  fi
  if command -v aapt2 >/dev/null 2>&1; then
    command -v aapt2
    return 0
  fi
  if [[ -d "${ANDROID_SDK:-}/build-tools" ]]; then
    find "$ANDROID_SDK/build-tools" -name aapt2 -type f 2>/dev/null | sort -r | head -n 1
    return 0
  fi
  return 1
}

find_apkanalyzer() {
  if [[ -n "${APKANALYZER:-}" ]]; then
    if [[ -x "$APKANALYZER" ]]; then
      printf '%s\n' "$APKANALYZER"
      return 0
    fi
    return 1
  fi
  if command -v apkanalyzer >/dev/null 2>&1; then
    command -v apkanalyzer
    return 0
  fi
  return 1
}

audit_apk_permissions() {
  local apk_path="$1"
  local expected_app_id="${2:-}"
  [[ -f "$apk_path" ]] || { echo "error: APK not found: $apk_path" >&2; return 1; }

  local aapt2_bin=""
  local apkanalyzer_bin=""
  local perms_out=""
  aapt2_bin="$(find_aapt2 || true)"
  apkanalyzer_bin="$(find_apkanalyzer || true)"

  if [[ -n "$aapt2_bin" && -x "$aapt2_bin" ]]; then
    perms_out="$("$aapt2_bin" dump permissions "$apk_path")"
    if [[ -n "$expected_app_id" ]]; then
      local badging_out pkg_name
      badging_out="$("$aapt2_bin" dump badging "$apk_path")"
      pkg_name="$(python3 - "$badging_out" <<'PY'
import re, sys
m = re.search(r"package:\s+name='([^']+)'", sys.argv[1])
print(m.group(1) if m else "")
PY
)"
      if [[ -z "$pkg_name" ]]; then
        echo "error: could not read package name from aapt2 dump badging ($apk_path)" >&2
        return 1
      fi
      if [[ "$pkg_name" != "$expected_app_id" ]]; then
        echo "error: APK package name '$pkg_name' does not match expected --application-id '$expected_app_id'" >&2
        return 1
      fi
    fi
  elif [[ -n "$apkanalyzer_bin" && -x "$apkanalyzer_bin" ]]; then
    perms_out="$("$apkanalyzer_bin" manifest permissions "$apk_path")"
    if [[ -n "$expected_app_id" ]]; then
      local pkg_name
      pkg_name="$("$apkanalyzer_bin" manifest application-id "$apk_path" | tr -d '[:space:]')"
      if [[ "$pkg_name" != "$expected_app_id" ]]; then
        echo "error: APK application-id '$pkg_name' does not match expected --application-id '$expected_app_id'" >&2
        return 1
      fi
    fi
  else
    echo "error: neither aapt2 nor apkanalyzer available; refusing to skip APK permission audit" >&2
    return 1
  fi

  echo "$perms_out"
  for perm in "${FORBIDDEN_PERMS[@]}"; do
    if grep -qF "$perm" <<<"$perms_out"; then
      echo "error: FORBIDDEN permission found in $apk_path: $perm" >&2
      return 1
    fi
  done
  echo "==> Permission audit PASSED: zero forbidden permissions in $apk_path"
}

if [[ -n "$AUDIT_MANIFEST" ]]; then
  audit_manifest_xml "$AUDIT_MANIFEST"
  exit 0
fi

if [[ -n "$AUDIT_APK_PERMISSIONS" ]]; then
  ANDROID_SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/opt/android-sdk}}"
  expected_id=""
  if [[ "$APPLICATION_ID_EXPLICIT" -eq 1 ]]; then
    expected_id="$APPLICATION_ID"
  fi
  audit_apk_permissions "$AUDIT_APK_PERMISSIONS" "$expected_id"
  exit 0
fi

if [[ -n "$AUDIT_APK" ]]; then
  audit_apk_elf_deps "$AUDIT_APK"
  exit 0
fi

if [[ -z "$VERSION" ]]; then
  VERSION="$(python3 - "$RUST_DIR/Cargo.toml" <<'PY'
import re, sys
from pathlib import Path
text = Path(sys.argv[1]).read_text(encoding="utf-8")
m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.MULTILINE)
print(m.group(1) if m else "0.58.0")
PY
)"
fi

if [[ -z "$VERSION_CODE" ]]; then
  # Canonical F-Droid per-ABI formula (docs/ANDROID.md, scripts/tauri-android-helpers.py):
  #   (major * 1_000_000 + minor * 1_000 + patch) * 10 + abi_digit
  # where arm64-v8a has abi_digit = 2 (e.g. 0.58.0 -> 580002, strictly above Tauri v2 48000 / 540002).
  VERSION_CODE="$(python3 - "$VERSION" "$ABI" <<'PY'
import re, sys
ver, abi = sys.argv[1], sys.argv[2]
m = re.match(r'^(\d+)\.(\d+)\.(\d+)(?:[-+].*)?$', ver.strip())
if not m:
    print(f"error: invalid semantic version '{ver}'", file=sys.stderr)
    sys.exit(2)
major, minor, patch = int(m.group(1)), int(m.group(2)), int(m.group(3))
if major >= 210 or minor >= 1000 or patch >= 1000:
    print(f"error: version '{ver}' exceeds Android versionCode bounds (major<210, minor/patch<1000)", file=sys.stderr)
    sys.exit(2)
abi_digits = {"arm64-v8a": 2}
code = (major * 1_000_000 + minor * 1_000 + patch) * 10 + abi_digits[abi]
print(code if code > 0 else 2)
PY
)"
fi

if ! [[ "$VERSION_CODE" =~ ^[1-9][0-9]*$ ]]; then
  echo "error: --version-code must be a positive integer, got '$VERSION_CODE'" >&2
  exit 2
fi

GRADLE_TASK=":androidApp:assembleRelease"
APK_GLOB="$MOBILE_DIR/androidApp/build/outputs/apk/release"
if [[ "$BUILD_TYPE" == "debug" ]]; then
  GRADLE_TASK=":androidApp:assembleDebug"
  APK_GLOB="$MOBILE_DIR/androidApp/build/outputs/apk/debug"
fi

if [[ "$PRINT_BUILD_PLAN" -eq 1 ]]; then
  cat <<EOF
abi=$ABI
blood_target=$BLOOD_TARGET
rust_target=$RUST_TARGET
application_id=$APPLICATION_ID
version_name=$VERSION
version_code=$VERSION_CODE
build_type=$BUILD_TYPE
gradle_task=$GRADLE_TASK
gradle_args=-PbrulionVersionName=$VERSION -PbrulionVersionCode=$VERSION_CODE -PbrulionApplicationId=$APPLICATION_ID -PbrulionAbiFilters=$ABI
apk_name=brulion-native-${VERSION}-android-${ABI}.apk
EOF
  exit 0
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
NDK_ROOT="$(cd "$NDK_BIN/../../../../.." 2>/dev/null && pwd || true)"
READELF_BIN="$(find_readelf)"

find_ndk_libcxx_shared() {
  local candidates=(
    "$NDK_BIN/../sysroot/usr/lib/aarch64-linux-android/libc++_shared.so"
  )
  local root
  for root in "$NDK_ROOT" "${NDK_HOME:-}" "${ANDROID_NDK_HOME:-}" "${ANDROID_NDK_LATEST_HOME:-}"; do
    [[ -n "$root" && -d "$root" ]] || continue
    candidates+=(
      "$root/sources/cxx-stl/llvm-libc++/libs/arm64-v8a/libc++_shared.so"
    )
  done
  local p
  for p in "${candidates[@]}"; do
    if [[ -f "$p" ]]; then
      printf '%s\n' "$p"
      return 0
    fi
  done
  for root in "$NDK_ROOT" "${NDK_HOME:-}" "${ANDROID_NDK_HOME:-}" "${ANDROID_NDK_LATEST_HOME:-}"; do
    [[ -n "$root" && -d "$root" ]] || continue
    p=""
    IFS= read -r p < <(find "$root" -path '*/aarch64-linux-android/libc++_shared.so' -type f 2>/dev/null | sort) || true
    if [[ -n "$p" && -f "$p" ]]; then
      printf '%s\n' "$p"
      return 0
    fi
  done
  return 1
}

ensure_soname() {
  local so_path="$1"
  local expected_soname="$2"
  local dyn_section soname_line
  dyn_section="$("$READELF_BIN" -d "$so_path")"
  soname_line="$(grep -F '(SONAME)' <<<"$dyn_section" || true)"
  if [[ -n "$soname_line" ]]; then
    if grep -Fq "[$expected_soname]" <<<"$soname_line"; then
      return 0
    fi
    echo "warning: $(basename "$so_path") has unexpected DT_SONAME (expected [$expected_soname]): $soname_line" >&2
  fi
  if command -v patchelf >/dev/null 2>&1; then
    chmod u+w "$so_path"
    patchelf --set-soname "$expected_soname" "$so_path"
    echo "==> Set DT_SONAME=$expected_soname on $(basename "$so_path")"
  else
    echo "warning: $(basename "$so_path") lacks DT_SONAME=$expected_soname and patchelf is not installed" >&2
  fi
}

report_load_alignment() {
  local so_path="$1"
  local seg_out
  seg_out="$("$READELF_BIN" -l -W "$so_path")"
  python3 - "$so_path" "$seg_out" <<'PY'
import os, re, sys
so_path, text = sys.argv[1], sys.argv[2]
aligns = []
for line in text.splitlines():
    if re.match(r"^\s*LOAD\s+", line):
        toks = line.split()
        if toks:
            try:
                aligns.append(int(toks[-1], 0))
            except ValueError:
                pass
name = os.path.basename(so_path)
if not aligns:
    print(f"warning: {name}: no PT_LOAD segments found", file=sys.stderr)
else:
    min_align = min(aligns)
    if min_align >= 0x4000:
        print(f"    {name}: min PT_LOAD align=0x{min_align:x} (16 KB OK)")
    else:
        print(f"warning: {name}: min PT_LOAD align=0x{min_align:x} (below 16 KB)", file=sys.stderr)
PY
}

echo "==> 0. Auditing source AndroidManifest.xml (strict zero forbidden permissions)..."
audit_manifest_xml "$MOBILE_DIR/androidApp/src/main/AndroidManifest.xml"

mkdir -p "$JNILIBS_DIR" "$OUT_DIR"

echo "==> 1. Building/staging libbrulion_blood.so ($ABI / $BLOOD_TARGET)..."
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
ensure_soname "$JNILIBS_DIR/libbrulion_blood.so" "libbrulion_blood.so"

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
ensure_soname "$JNILIBS_DIR/libbrulion_platform_ffi.so" "libbrulion_platform_ffi.so"

echo "==> 3. Compiling libbrulion_mobile_jni.so with Android NDK clang..."
"$NDK_CLANG" -shared -fPIC -std=c11 -Wall -Wextra -Werror -Wpedantic -O2 \
  -I"$ROOT/contracts" \
  "$MOBILE_DIR/jni/brulion_mobile_jni.c" \
  -L"$JNILIBS_DIR" -Wl,-rpath,'$ORIGIN' -Wl,-z,max-page-size=16384 \
  -Wl,-soname,libbrulion_mobile_jni.so \
  -lbrulion_blood -lbrulion_platform_ffi \
  -o "$JNILIBS_DIR/libbrulion_mobile_jni.so"

echo "==> 3b. Checking DT_NEEDED for libc++_shared.so and PT_LOAD alignment..."
rm -f "$JNILIBS_DIR/libc++_shared.so"
libcxx_requirers=()
for so_path in \
  "$JNILIBS_DIR/libbrulion_blood.so" \
  "$JNILIBS_DIR/libbrulion_platform_ffi.so" \
  "$JNILIBS_DIR/libbrulion_mobile_jni.so"; do
  dyn_section="$("$READELF_BIN" -d "$so_path")"
  needed_lines="$(grep -F '(NEEDED)' <<<"$dyn_section" || true)"
  if grep -Fq "[libc++_shared.so]" <<<"$needed_lines"; then
    libcxx_requirers+=("$(basename "$so_path")")
  fi
done

if [[ ${#libcxx_requirers[@]} -gt 0 ]]; then
  cxx_shared="$(find_ndk_libcxx_shared || true)"
  if [[ -z "$cxx_shared" ]]; then
    echo "error: ${libcxx_requirers[*]} requires libc++_shared.so, but it was not found in NDK ($NDK_BIN / ${NDK_ROOT:-unknown})" >&2
    exit 1
  fi
  cp "$cxx_shared" "$JNILIBS_DIR/libc++_shared.so"
  chmod u+w "$JNILIBS_DIR/libc++_shared.so"
  if [[ -x "$NDK_BIN/llvm-strip" ]]; then
    "$NDK_BIN/llvm-strip" --strip-unneeded "$JNILIBS_DIR/libc++_shared.so"
  fi
  echo "==> Bundled libc++_shared.so from $cxx_shared (required by: ${libcxx_requirers[*]})"
else
  echo "==> libc++_shared.so not required by staged native libraries"
fi

echo "==> Staged arm64-v8a native libraries:"
ls -lh "$JNILIBS_DIR/"*.so
for so_path in "$JNILIBS_DIR/"*.so; do
  report_load_alignment "$so_path"
done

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

echo "==> 5. Auditing APK permissions and package ID (fail-closed)..."
audit_apk_permissions "$DEST_APK" "$APPLICATION_ID"

echo "==> 6. Auditing APK ELF DT_NEEDED closure..."
audit_apk_elf_deps "$DEST_APK"
