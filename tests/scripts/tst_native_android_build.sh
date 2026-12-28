#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Tests scripts/native-android-build.sh --audit-apk ELF DT_NEEDED closure audit:
#   - syntax check and --help documentation
#   - rejects missing APK, corrupt non-ZIP file, APK with no lib/*/*.so, and missing readelf
#   - FAIL-FIRST regression test: APK with libbrulion_platform_ffi.so requiring libc++_shared.so
#     and WITHOUT lib/arm64-v8a/libc++_shared.so bundled MUST fail naming libc++_shared.so
#   - rejects leaked absolute build path in DT_NEEDED (e.g. /tmp/.../libbrulion_blood.so)
#   - rejects unknown non-system DT_NEEDED (e.g. libmissing_vendor.so)
#   - rejects cross-ABI mismatch (libc++_shared.so only in lib/x86_64/, missing in lib/arm64-v8a/)
#   - passes when libc++_shared.so is bundled alongside and system deps use Android NDK allowlist
#   - handles APK paths with spaces and Polish diacritics (ąćęłńóśźż)
#
# Usage: tests/scripts/tst_native_android_build.sh [path/to/native-android-build.sh]
set -euo pipefail

script=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../../scripts/native-android-build.sh}")
[[ -f $script ]] || {
  echo "error: script not found: $script" >&2
  exit 2
}

command -v cc >/dev/null 2>&1 || {
  echo "error: cc is required to build synthetic ELF fixtures" >&2
  exit 2
}
command -v python3 >/dev/null 2>&1 || {
  echo "error: python3 is required" >&2
  exit 2
}
if ! command -v readelf >/dev/null 2>&1 && ! command -v llvm-readelf >/dev/null 2>&1; then
  echo "error: readelf or llvm-readelf is required" >&2
  exit 2
fi

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

failed=0
pass() { printf 'PASS   : %s\n' "$1"; }
fail() {
  printf 'FAIL!  : %s\n' "$1"
  failed=$((failed + 1))
}
expect() {
  local what=$1
  shift
  if "$@"; then pass "$what"; else fail "$what"; fi
}

status=0
out=""
err=""
run_script() {
  status=0
  out=$(bash "$script" "$@" 2>"$tmp/err") || status=$?
  err=$(<"$tmp/err")
}
combined_has() {
  grep -qF -- "$1" <<<"$out"$'\n'"$err"
}

# Helper to pack ZIP entries as an APK using Python zipfile (handles Unicode/spaces reliably).
make_apk() {
  local apk_path=$1
  shift
  python3 - "$apk_path" "$@" <<'PY'
import sys, zipfile
apk_path = sys.argv[1]
pairs = sys.argv[2:]
with zipfile.ZipFile(apk_path, "w") as zf:
    zf.writestr("AndroidManifest.xml", b"placeholder")
    for item in pairs:
        arcname, src = item.split("=", 1)
        zf.write(src, arcname)
PY
}

# Build minimal valid ELF shared objects using -nostdlib so Linux host libc.so.6 is NOT pulled in.
fixtures="$tmp/elf"
mkdir -p "$fixtures"

make_stub_so() {
  local out_path=$1
  local soname=$2
  shift 2
  cc -shared -fPIC -nostdlib -x c /dev/null -Wl,-soname,"$soname" "$@" -o "$out_path"
}

# Stub Android public system libs (never bundled in APK)
make_stub_so "$fixtures/libc.so" "libc.so"
make_stub_so "$fixtures/libm.so" "libm.so"
make_stub_so "$fixtures/libdl.so" "libdl.so"
make_stub_so "$fixtures/liblog.so" "liblog.so"

# Stub libc++_shared.so (NOT a system library — must be bundled!)
make_stub_so "$fixtures/libc++_shared.so" "libc++_shared.so" \
  -L"$fixtures" -Wl,--no-as-needed -l:libc.so -l:libm.so -l:libdl.so

# Stub libbrulion_blood.so (public system deps only)
make_stub_so "$fixtures/libbrulion_blood.so" "libbrulion_blood.so" \
  -L"$fixtures" -Wl,--no-as-needed -l:libc.so -l:libdl.so

# Stub libbrulion_platform_ffi.so requiring libc++_shared.so
make_stub_so "$fixtures/libbrulion_platform_ffi.so" "libbrulion_platform_ffi.so" \
  -L"$fixtures" -Wl,--no-as-needed -l:libc++_shared.so -l:libc.so -l:liblog.so

# Stub libbrulion_mobile_jni.so linking blood + platform_ffi cleanly
make_stub_so "$fixtures/libbrulion_mobile_jni.so" "libbrulion_mobile_jni.so" \
  -L"$fixtures" -Wl,--no-as-needed -l:libbrulion_blood.so -l:libbrulion_platform_ffi.so -l:libc.so

# Stub with a leaked absolute build path in DT_NEEDED
make_stub_so "$fixtures/leaked_blood.so" "/tmp/brulion-build/libbrulion_blood.so"
make_stub_so "$fixtures/jni_leaked_path.so" "libbrulion_mobile_jni.so" \
  -L"$fixtures" -Wl,--no-as-needed -l:leaked_blood.so -l:libc.so

# Stub needing an unknown non-system vendor library
make_stub_so "$fixtures/libmissing_vendor.so" "libmissing_vendor.so"
make_stub_so "$fixtures/ffi_missing_vendor.so" "libbrulion_platform_ffi.so" \
  -L"$fixtures" -Wl,--no-as-needed -l:libmissing_vendor.so -l:libc.so

# 1. Syntax check
expect "scripts/native-android-build.sh passes bash -n" bash -n "$script"

# 2. --help documents --audit-apk
run_script --help
expect "--help exits 0" test "$status" = 0
expect "--help documents --audit-apk" combined_has "--audit-apk"

# 3. FAIL-FIRST regression: missing libc++_shared.so in lib/arm64-v8a/
apk_missing_libcxx="$tmp/missing-libcxx.apk"
make_apk "$apk_missing_libcxx" \
  "lib/arm64-v8a/libbrulion_blood.so=$fixtures/libbrulion_blood.so" \
  "lib/arm64-v8a/libbrulion_platform_ffi.so=$fixtures/libbrulion_platform_ffi.so" \
  "lib/arm64-v8a/libbrulion_mobile_jni.so=$fixtures/libbrulion_mobile_jni.so"

run_script --audit-apk "$apk_missing_libcxx"
expect "missing libc++_shared.so exits non-zero" test "$status" != 0
expect "missing libc++_shared.so names libc++_shared.so" combined_has "libc++_shared.so"
expect "missing libc++_shared.so names libbrulion_platform_ffi.so" combined_has "libbrulion_platform_ffi.so"

# 4. Leaked absolute build path in DT_NEEDED (even when sibling file exists!)
apk_leaked="$tmp/leaked-path.apk"
make_apk "$apk_leaked" \
  "lib/arm64-v8a/libbrulion_blood.so=$fixtures/libbrulion_blood.so" \
  "lib/arm64-v8a/libbrulion_mobile_jni.so=$fixtures/jni_leaked_path.so"

run_script --audit-apk "$apk_leaked"
expect "leaked DT_NEEDED build path exits non-zero" test "$status" != 0
expect "leaked DT_NEEDED build path names leaked path" combined_has "/tmp/brulion-build/libbrulion_blood.so"

# 5. Unknown non-system vendor library
apk_vendor="$tmp/missing-vendor.apk"
make_apk "$apk_vendor" \
  "lib/arm64-v8a/libbrulion_platform_ffi.so=$fixtures/ffi_missing_vendor.so"

run_script --audit-apk "$apk_vendor"
expect "unknown non-system DT_NEEDED exits non-zero" test "$status" != 0
expect "unknown non-system DT_NEEDED names libmissing_vendor.so" combined_has "libmissing_vendor.so"

# 6. Cross-ABI isolation: libc++_shared.so in x86_64 must NOT satisfy arm64-v8a
apk_wrong_abi="$tmp/wrong-abi.apk"
make_apk "$apk_wrong_abi" \
  "lib/arm64-v8a/libbrulion_platform_ffi.so=$fixtures/libbrulion_platform_ffi.so" \
  "lib/x86_64/libc++_shared.so=$fixtures/libc++_shared.so"

run_script --audit-apk "$apk_wrong_abi"
expect "libc++_shared.so in wrong ABI dir exits non-zero" test "$status" != 0
expect "wrong ABI dir error mentions arm64-v8a" combined_has "arm64-v8a"
expect "wrong ABI dir error mentions libc++_shared.so" combined_has "libc++_shared.so"

# 7. Valid APK bundling libc++_shared.so alongside (with Polish diacritics & spaces in APK path)
apk_ok="$tmp/brulion test żółć ąćęłńóśźż.apk"
make_apk "$apk_ok" \
  "lib/arm64-v8a/libbrulion_blood.so=$fixtures/libbrulion_blood.so" \
  "lib/arm64-v8a/libbrulion_platform_ffi.so=$fixtures/libbrulion_platform_ffi.so" \
  "lib/arm64-v8a/libbrulion_mobile_jni.so=$fixtures/libbrulion_mobile_jni.so" \
  "lib/arm64-v8a/libc++_shared.so=$fixtures/libc++_shared.so"

run_script --audit-apk "$apk_ok"
expect "valid APK with bundled libc++_shared.so exits 0" test "$status" = 0
expect "valid APK prints PASSED" combined_has "PASSED"

# 8. APK with zero lib/*/*.so entries fails clearly (never silently passes)
apk_empty="$tmp/no-libs.apk"
make_apk "$apk_empty"

run_script --audit-apk "$apk_empty"
expect "APK with no native libraries exits non-zero" test "$status" != 0

# 9. Corrupt / non-ZIP file fails clearly
apk_corrupt="$tmp/corrupt.apk"
printf 'not a zip archive\n' >"$apk_corrupt"
run_script --audit-apk "$apk_corrupt"
expect "corrupt APK exits non-zero" test "$status" != 0

# 10. Non-existent APK fails clearly
run_script --audit-apk "$tmp/does-not-exist.apk"
expect "missing APK path exits non-zero" test "$status" != 0

# 11. Missing readelf binary fails explicitly (never silently skips)
status=0
out=$(READELF="$tmp/nonexistent-readelf" bash "$script" --audit-apk "$apk_ok" 2>"$tmp/err") || status=$?
err=$(<"$tmp/err")
expect "missing readelf exits non-zero" test "$status" != 0
expect "missing readelf mentions readelf" combined_has "readelf"

# 12. Invalid ELF inside lib/arm64-v8a/ fails explicitly
printf 'not an elf\n' >"$fixtures/broken.so"
apk_bad_elf="$tmp/bad-elf.apk"
make_apk "$apk_bad_elf" \
  "lib/arm64-v8a/libbrulion_blood.so=$fixtures/broken.so"
run_script --audit-apk "$apk_bad_elf"
expect "non-ELF .so inside APK exits non-zero" test "$status" != 0

if [[ $failed -ne 0 ]]; then
  printf '\n%d assertion(s) failed\n' "$failed" >&2
  exit 1
fi
printf '\nAll native Android APK audit tests passed.\n'
