#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Tests scripts/native-android-build.sh:
#   - syntax check, --help documentation, Blood v0.0.24 --abi arm64-v8a enforcement
#   - F-Droid cutover --application-id validation & canonical per-ABI versionCode (> Tauri v2)
#   - deterministic --print-build-plan output (never stubs unsupported ABIs)
#   - --audit-manifest XML permission audit (zero forbidden permissions, ignores XML comments)
#   - --audit-apk-permissions binary APK audit (fail-closed if aapt2/apkanalyzer missing, package ID check)
#   - --audit-apk ELF DT_NEEDED closure audit:
#     * rejects missing APK, corrupt non-ZIP file, APK with no lib/*/*.so, and missing readelf
#     * FAIL-FIRST regression test: APK with libbrulion_platform_ffi.so requiring libc++_shared.so
#       and WITHOUT lib/arm64-v8a/libc++_shared.so bundled MUST fail naming libc++_shared.so
#     * rejects leaked absolute build path in DT_NEEDED (e.g. /tmp/.../libbrulion_blood.so)
#     * rejects unknown non-system DT_NEEDED (e.g. libmissing_vendor.so)
#     * rejects cross-ABI mismatch (libc++_shared.so only in lib/x86_64/, missing in lib/arm64-v8a/)
#     * passes when libc++_shared.so is bundled alongside and system deps use Android NDK allowlist
#     * handles APK paths with spaces and Polish diacritics (ąćęłńóśźż)
#   - mobile/androidApp/build.gradle.kts deterministic F-Droid & androidTest readiness checks
#
# Usage: tests/scripts/tst_native_android_build.sh [path/to/native-android-build.sh]
set -euo pipefail

script=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../../scripts/native-android-build.sh}")
repo_root=$(realpath -- "$(dirname -- "$script")/..")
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

# 13. Blood v0.0.24 --abi enforcement (only arm64-v8a / android-arm64 is supported)
for bad_abi in x86_64 android-x86_64 armeabi-v7a x86; do
  run_script --abi "$bad_abi" --print-build-plan
  expect "unsupported --abi $bad_abi exits non-zero" test "$status" != 0
  expect "unsupported --abi $bad_abi names android-arm64" combined_has "android-arm64"
done

# 14. F-Droid cutover --application-id & canonical per-ABI versionCode (> Tauri v2)
run_script --abi arm64-v8a --application-id io.github.januszbit.brulion --version 0.58.0 --print-build-plan
expect "F-Droid --print-build-plan exits 0" test "$status" = 0
expect "plan reports abi=arm64-v8a" combined_has "abi=arm64-v8a"
expect "plan reports blood_target=android-arm64" combined_has "blood_target=android-arm64"
expect "plan reports rust_target=aarch64-linux-android" combined_has "rust_target=aarch64-linux-android"
expect "plan reports application_id=io.github.januszbit.brulion" combined_has "application_id=io.github.januszbit.brulion"
expect "plan uses canonical per-ABI versionCode 580002 (> Tauri v2 48000/540002)" combined_has "version_code=580002"
expect "plan emits -PbrulionApplicationId=io.github.januszbit.brulion" combined_has "-PbrulionApplicationId=io.github.januszbit.brulion"
expect "plan emits -PbrulionAbiFilters=arm64-v8a" combined_has "-PbrulionAbiFilters=arm64-v8a"

run_script --version 0.58.1 --print-build-plan
expect "patch bump versionCode is 580012" combined_has "version_code=580012"

# 15. Invalid --application-id rejected explicitly
for bad_id in "bad id" "singleword" "io.github..bad" "123.bad.id" ""; do
  run_script --application-id "$bad_id" --print-build-plan
  expect "invalid --application-id '$bad_id' exits non-zero" test "$status" != 0
done

# 16. --audit-manifest on real AndroidManifest.xml (zero forbidden permissions)
real_manifest="$repo_root/mobile/androidApp/src/main/AndroidManifest.xml"
run_script --audit-manifest "$real_manifest"
expect "real mobile AndroidManifest.xml passes --audit-manifest" test "$status" = 0

# 17. --audit-manifest rejects each forbidden permission (incl. uses-permission-sdk-23)
for perm in \
  android.permission.RECORD_AUDIO \
  android.permission.MODIFY_AUDIO_SETTINGS \
  android.permission.CAMERA \
  android.permission.ACCESS_NETWORK_STATE; do
  bad_manifest="$tmp/manifest-${perm##*.}.xml"
  cat >"$bad_manifest" <<XML
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
  <uses-permission android:name="$perm" />
  <application android:label="Test" />
</manifest>
XML
  run_script --audit-manifest "$bad_manifest"
  expect "--audit-manifest rejects $perm" test "$status" != 0
  expect "--audit-manifest names $perm" combined_has "$perm"
done

sdk23_manifest="$tmp/manifest-sdk23.xml"
cat >"$sdk23_manifest" <<'XML'
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
  <uses-permission-sdk-23 android:name="android.permission.CAMERA" />
  <application android:label="Test" />
</manifest>
XML
run_script --audit-manifest "$sdk23_manifest"
expect "--audit-manifest rejects uses-permission-sdk-23 CAMERA" test "$status" != 0

comment_manifest="$tmp/manifest-comment.xml"
cat >"$comment_manifest" <<'XML'
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
  <!-- Never add android.permission.CAMERA or android.permission.RECORD_AUDIO -->
  <uses-permission android:name="android.permission.POST_NOTIFICATIONS" />
  <application android:label="Test" />
</manifest>
XML
run_script --audit-manifest "$comment_manifest"
expect "--audit-manifest ignores forbidden permission names inside XML comments" test "$status" = 0

bad_xml_manifest="$tmp/manifest-broken.xml"
printf '<manifest><unclosed>\n' >"$bad_xml_manifest"
run_script --audit-manifest "$bad_xml_manifest"
expect "--audit-manifest rejects malformed XML" test "$status" != 0

# 18. --audit-apk-permissions (mock aapt2 + fail-closed when missing)
mock_bin="$tmp/mock-bin"
mkdir -p "$mock_bin"
cat >"$mock_bin/aapt2-clean" <<'SH'
#!/usr/bin/env bash
if [[ "$1" == "dump" && "$2" == "permissions" ]]; then
  cat <<'OUT'
package: io.github.januszbit.brulion
uses-permission: name='android.permission.POST_NOTIFICATIONS'
uses-permission: name='android.permission.SCHEDULE_EXACT_ALARM'
OUT
elif [[ "$1" == "dump" && "$2" == "badging" ]]; then
  echo "package: name='io.github.januszbit.brulion' versionCode='580002' versionName='0.58.0'"
fi
SH
chmod +x "$mock_bin/aapt2-clean"

cat >"$mock_bin/aapt2-forbidden" <<'SH'
#!/usr/bin/env bash
if [[ "$1" == "dump" && "$2" == "permissions" ]]; then
  cat <<'OUT'
package: io.github.januszbit.brulion
uses-permission: name='android.permission.RECORD_AUDIO'
OUT
elif [[ "$1" == "dump" && "$2" == "badging" ]]; then
  echo "package: name='io.github.januszbit.brulion' versionCode='580002' versionName='0.58.0'"
fi
SH
chmod +x "$mock_bin/aapt2-forbidden"

status=0
out=$(AAPT2="$mock_bin/aapt2-clean" bash "$script" --audit-apk-permissions "$apk_ok" --application-id io.github.januszbit.brulion 2>"$tmp/err") || status=$?
err=$(<"$tmp/err")
expect "--audit-apk-permissions passes clean APK with matching F-Droid applicationId" test "$status" = 0

status=0
out=$(AAPT2="$mock_bin/aapt2-clean" bash "$script" --audit-apk-permissions "$apk_ok" --application-id io.github.januszbit.brulion.mobile 2>"$tmp/err") || status=$?
err=$(<"$tmp/err")
expect "--audit-apk-permissions rejects mismatched applicationId" test "$status" != 0
expect "--audit-apk-permissions names expected applicationId on mismatch" combined_has "io.github.januszbit.brulion.mobile"

status=0
out=$(AAPT2="$mock_bin/aapt2-forbidden" bash "$script" --audit-apk-permissions "$apk_ok" 2>"$tmp/err") || status=$?
err=$(<"$tmp/err")
expect "--audit-apk-permissions rejects forbidden RECORD_AUDIO" test "$status" != 0
expect "--audit-apk-permissions names RECORD_AUDIO" combined_has "RECORD_AUDIO"

status=0
out=$(AAPT2="$tmp/no-aapt2" APKANALYZER="$tmp/no-apkanalyzer" bash "$script" --audit-apk-permissions "$apk_ok" 2>"$tmp/err") || status=$?
err=$(<"$tmp/err")
expect "--audit-apk-permissions fails closed when neither aapt2 nor apkanalyzer is available" test "$status" != 0

# 19. Deterministic F-Droid packaging & instrumentation test setup in mobile/androidApp/build.gradle.kts
gradle_file="$repo_root/mobile/androidApp/build.gradle.kts"
expect "build.gradle.kts defaults brulionAbiFilters to arm64-v8a only (no x86_64 stub)" \
  python3 - "$gradle_file" <<'PY'
import pathlib, sys
text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
assert 'listOf("arm64-v8a")' in text and 'listOf("arm64-v8a", "x86_64")' not in text
PY
expect "build.gradle.kts disables DependencyInfoBlock for reproducible F-Droid builds" \
  python3 - "$gradle_file" <<'PY'
import pathlib, sys
text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
assert "includeInApk = false" in text and "includeInBundle = false" in text
PY
expect "build.gradle.kts sets useLegacyPackaging = false for 16 KB page alignment" \
  python3 - "$gradle_file" <<'PY'
import pathlib, sys
text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
assert "useLegacyPackaging = false" in text
PY
expect "build.gradle.kts wires AndroidJUnitRunner and Compose UI androidTest dependencies" \
  python3 - "$gradle_file" <<'PY'
import pathlib, sys
text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
assert 'testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"' in text
assert "androidx.compose.ui:ui-test-junit4:" in text
assert "androidx.compose.ui:ui-test-manifest:" in text
assert "androidx.test.ext:junit:" in text
PY

if [[ $failed -ne 0 ]]; then
  printf '\n%d assertion(s) failed\n' "$failed" >&2
  exit 1
fi
printf '\nAll native Android APK audit tests passed.\n'
