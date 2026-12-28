#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Regression tests for scripts/native-linux-pack.sh:
#   - Reproduces the v0.58.0 defect where a libbrulion_blood.so without DT_SONAME causes GNU ld
#     to embed a temporary /tmp/.../libbrulion_blood.so path in DT_NEEDED (ignored by LD_LIBRARY_PATH).
#   - Verifies scripts/native-linux-pack.sh sets DT_SONAME on libbrulion_blood.so (and on
#     libbrulion_platform_ffi.so only when missing), preserves an existing SONAME, sets
#     DT_RUNPATH to $ORIGIN/../lib on brulion-gtk4, deletes $LIB_BUILD_DIR and $MESON_BUILD_DIR
#     BEFORE running smoke checks, audits readelf -d on all three staged ELF binaries, and produces
#     a .tar.gz that extracts cleanly to a new directory (including Polish diacritics) and runs
#     both standalone (without LD_LIBRARY_PATH) and via bin/brulion.
#   - Verifies clean error handling when patchelf is missing, when readelf/llvm-readelf is missing
#     without --skip-smoke, and when a staged ELF contains a forbidden /tmp/ dynamic entry.
#
# Usage: tests/scripts/tst_native_linux_pack.sh [path/to/native-linux-pack.sh]
set -euo pipefail

script=$(realpath -- "${1:-$(dirname -- "${BASH_SOURCE[0]}")/../../scripts/native-linux-pack.sh}")
[[ -f "$script" ]] || {
  echo "ERROR: missing script: $script" >&2
  exit 2
}

for tool in patchelf readelf gcc ldd tar mktemp; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "ERROR: required test tool not found: $tool" >&2
    exit 2
  fi
done

tmp=$(mktemp -d "${TMPDIR:-/tmp}/tst-native-linux-pack.XXXXXX")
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

# 1. Syntax check
expect "scripts/native-linux-pack.sh passes bash -n" bash -n "$script"

# 2. Build synthetic C libraries WITHOUT -Wl,-soname (matching v0.58.0 Blood output)
src="$tmp/src"
pre="$tmp/prebuilt"
mkdir -p "$src" "$pre"

cat >"$src/blood.c" <<'EOF'
int brulion_blood_ping(void) { return 42; }
EOF

cat >"$src/ffi.c" <<'EOF'
int brulion_ffi_ping(void) { return 7; }
EOF

cat >"$src/main.c" <<'EOF'
extern int brulion_blood_ping(void);
int main(void) { return brulion_blood_ping() == 42 ? 0 : 1; }
EOF

gcc -shared -fPIC -o "$pre/libbrulion_blood.so" "$src/blood.c"
gcc -shared -fPIC -o "$pre/libbrulion_platform_ffi.so" "$src/ffi.c"
gcc -shared -fPIC -Wl,-soname,libbrulion_custom_ffi.so.1 \
  -o "$pre/libbrulion_platform_ffi_with_soname.so" "$src/ffi.c"

expect "synthetic libbrulion_blood.so starts with no SONAME" \
  test -z "$(patchelf --print-soname "$pre/libbrulion_blood.so")"
expect "synthetic libbrulion_platform_ffi.so starts with no SONAME" \
  test -z "$(patchelf --print-soname "$pre/libbrulion_platform_ffi.so")"
expect "control FFI lib starts with custom SONAME" \
  test "$(patchelf --print-soname "$pre/libbrulion_platform_ffi_with_soname.so")" = "libbrulion_custom_ffi.so.1"

# 3. Reproduce the exact v0.58.0 defect directly (unpatched .so -> /tmp/... DT_NEEDED fails after delete)
repro_dir="$tmp/repro-libs"
repro_stage="$tmp/repro-stage"
mkdir -p "$repro_dir" "$repro_stage/lib" "$repro_stage/bin"
cp "$pre/libbrulion_blood.so" "$repro_dir/libbrulion_blood.so"
gcc -o "$repro_stage/bin/brulion-gtk4" "$src/main.c" "$repro_dir/libbrulion_blood.so"
cp "$repro_dir/libbrulion_blood.so" "$repro_stage/lib/libbrulion_blood.so"
repro_needed="$(readelf -d "$repro_stage/bin/brulion-gtk4" | grep '(NEEDED)' || true)"
expect "unpatched control records /tmp/... in DT_NEEDED" \
  grep -qF "$repro_dir/libbrulion_blood.so" <<<"$repro_needed"
rm -rf "$repro_dir"
repro_rc=0
LD_LIBRARY_PATH="$repro_stage/lib" "$repro_stage/bin/brulion-gtk4" >"$tmp/repro.out" 2>"$tmp/repro.err" || repro_rc=$?
expect "unpatched control fails to start even with LD_LIBRARY_PATH after build dir removal" \
  test "$repro_rc" -ne 0
expect "unpatched control reports missing shared object file" \
  grep -q "cannot open shared object file" "$tmp/repro.err"

# 4. Prepare fake meson, ninja, and xvfb-run wrapping real gcc and real extracted binary execution
fake_bin="$tmp/fake-bin"
mkdir -p "$fake_bin"
ORIG_PATH="$PATH"
export TST_ORIG_PATH="$ORIG_PATH"
export TST_MAIN_C="$src/main.c"
export TST_RAW_BLOOD="$pre/libbrulion_blood.so"
export TST_STATE_FILE="$tmp/meson-state"
export TST_XVFB_LOG="$tmp/xvfb-log"

cat >"$fake_bin/meson" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
sub="${1:-}"
shift || true
case "$sub" in
  setup)
    build_dir="$1"
    shift
    lib_dir=""
    for arg in "$@"; do
      case "$arg" in
        -Dbrulion_blood_libdir=*) lib_dir="${arg#-Dbrulion_blood_libdir=}" ;;
      esac
    done
    mkdir -p "$build_dir"
    printf '%s\n%s\n' "$build_dir" "$lib_dir" >"$TST_STATE_FILE"
    printf '%s\n' "$lib_dir" >"$build_dir/.lib_dir"
    ;;
  compile)
    build_dir=""
    while [[ $# -gt 0 ]]; do
      case "$1" in
        -C)
          build_dir="$2"
          shift 2
          ;;
        *)
          shift
          ;;
      esac
    done
    lib_dir="$(<"$build_dir/.lib_dir")"
    if [[ "${FAKE_MESON_LINK_RAW:-0}" -eq 1 ]]; then
      raw_dir="$build_dir/raw-nosoname"
      mkdir -p "$raw_dir"
      cp "$TST_RAW_BLOOD" "$raw_dir/libbrulion_blood.so"
      PATH="$TST_ORIG_PATH" gcc -o "$build_dir/brulion-gtk4" "$TST_MAIN_C" "$raw_dir/libbrulion_blood.so"
    else
      PATH="$TST_ORIG_PATH" gcc -o "$build_dir/brulion-gtk4" "$TST_MAIN_C" "$lib_dir/libbrulion_blood.so"
    fi
    ;;
  *)
    echo "fake meson: unexpected subcommand: $sub" >&2
    exit 2
    ;;
esac
EOF
chmod 0755 "$fake_bin/meson"

cat >"$fake_bin/ninja" <<'EOF'
#!/usr/bin/env bash
exit 0
EOF
chmod 0755 "$fake_bin/ninja"

cat >"$fake_bin/xvfb-run" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
# Shift off -a flag if provided
if [[ "${1:-}" == "-a" ]]; then
  shift
fi
# Assert build directories recorded by fake meson are already deleted before smoke checks!
if [[ -f "$TST_STATE_FILE" ]]; then
  build_dir="$(sed -n '1p' "$TST_STATE_FILE")"
  lib_dir="$(sed -n '2p' "$TST_STATE_FILE")"
  if [[ -e "$build_dir" ]]; then
    echo "ERROR: MESON_BUILD_DIR still exists during xvfb-run smoke check: $build_dir" >&2
    exit 98
  fi
  if [[ -e "$lib_dir" ]]; then
    echo "ERROR: LIB_BUILD_DIR still exists during xvfb-run smoke check: $lib_dir" >&2
    exit 99
  fi
  printf 'deleted:%s\ndeleted:%s\n' "$build_dir" "$lib_dir" >"$TST_XVFB_LOG"
fi
exec "$@"
EOF
chmod 0755 "$fake_bin/xvfb-run"

# Helper to inspect bracketed values of a given DT_* tag from readelf -d
elf_tag_values() {
  local tag="$1"
  local file="$2"
  readelf -d "$file" | sed -n "s/.*(${tag}).*\[\([^]]*\)\].*/\1/p"
}

# 5. Full pack run through scripts/native-linux-pack.sh with real synthetic .so files
out_dir="$tmp/out-zażółć"
rm -f "$TST_STATE_FILE" "$TST_XVFB_LOG"
pack_rc=0
PATH="$fake_bin:$ORIG_PATH" \
BRULION_BLOOD_LIB="$pre/libbrulion_blood.so" \
BRULION_RUST_FFI_LIB="$pre/libbrulion_platform_ffi.so" \
bash "$script" --out "$out_dir" --version "0.58.0-test" >"$tmp/pack.out" 2>"$tmp/pack.err" || pack_rc=$?
if [[ "$pack_rc" -ne 0 ]]; then
  echo "--- pack stdout ---"
  cat "$tmp/pack.out"
  echo "--- pack stderr ---"
  cat "$tmp/pack.err"
fi
expect "scripts/native-linux-pack.sh exits 0 with unpatched synthetic .so inputs" test "$pack_rc" -eq 0
expect "original BRULION_BLOOD_LIB was not mutated" \
  test -z "$(patchelf --print-soname "$pre/libbrulion_blood.so")"
expect "xvfb-run smoke check ran AFTER deleting LIB_BUILD_DIR and MESON_BUILD_DIR" \
  test -s "$TST_XVFB_LOG"

raw_arch="$(uname -m)"
case "$raw_arch" in
  x86_64|amd64) arch="x86_64" ;;
  aarch64|arm64) arch="aarch64" ;;
  *) arch="$raw_arch" ;;
esac
tar_path="$out_dir/brulion-native-0.58.0-test-linux-${arch}.tar.gz"
expect "tarball was created at expected path (with Polish dir name)" test -s "$tar_path"

# 6. Extract tarball to a brand new directory (with Polish diacritics) and verify ELF + runtime
extract_dir="$tmp/extracted-gęślą"
mkdir -p "$extract_dir"
if [[ -s "$tar_path" ]]; then
  tar -xzf "$tar_path" -C "$extract_dir"
  pkg_root="$extract_dir/brulion-native-0.58.0-test-linux-${arch}"
  gtk4_bin="$pkg_root/bin/brulion-gtk4"
  launcher="$pkg_root/bin/brulion"
  blood_so="$pkg_root/lib/libbrulion_blood.so"
  ffi_so="$pkg_root/lib/libbrulion_platform_ffi.so"

  expect "extracted libbrulion_blood.so has SONAME [libbrulion_blood.so]" \
    test "$(elf_tag_values SONAME "$blood_so")" = "libbrulion_blood.so"
  expect "extracted libbrulion_platform_ffi.so has SONAME [libbrulion_platform_ffi.so]" \
    test "$(elf_tag_values SONAME "$ffi_so")" = "libbrulion_platform_ffi.so"

  needed_vals="$(elf_tag_values NEEDED "$gtk4_bin")"
  expect "extracted brulion-gtk4 has bare DT_NEEDED libbrulion_blood.so" \
    grep -qxF "libbrulion_blood.so" <<<"$needed_vals"
  expect "extracted brulion-gtk4 has zero '/' path separators in DT_NEEDED" \
    bash -c '! grep -q "/" <<<"$1"' _ "$needed_vals"

  runpath_vals="$(elf_tag_values RUNPATH "$gtk4_bin")"
  expect "extracted brulion-gtk4 has DT_RUNPATH [\$ORIGIN/../lib]" \
    grep -qxF '$ORIGIN/../lib' <<<"$runpath_vals"

  bad_tmp=0
  for bin in "$gtk4_bin" "$blood_so" "$ffi_so"; do
    if readelf -d "$bin" | grep -E '\((NEEDED|RPATH|RUNPATH)\)' | grep -q '/tmp/'; then
      echo "FAIL!  : found /tmp/ in dynamic entries of $bin"
      readelf -d "$bin" | grep -E '\((NEEDED|RPATH|RUNPATH)\)'
      bad_tmp=1
    fi
  done
  expect "zero /tmp/ entries across NEEDED/RPATH/RUNPATH on all three staged ELF binaries" \
    test "$bad_tmp" -eq 0

  # Run brulion-gtk4 directly with empty LD_LIBRARY_PATH (proves $ORIGIN/../lib RUNPATH alone works)
  standalone_rc=0
  env -i PATH=/usr/bin:/bin "$gtk4_bin" >"$tmp/standalone.out" 2>"$tmp/standalone.err" || standalone_rc=$?
  expect "extracted brulion-gtk4 runs cleanly without LD_LIBRARY_PATH" test "$standalone_rc" -eq 0

  # Run launcher from an unrelated working directory
  launcher_rc=0
  (cd "$tmp" && env -i PATH=/usr/bin:/bin "$launcher" >"$tmp/launcher.out" 2>"$tmp/launcher.err") || launcher_rc=$?
  expect "extracted bin/brulion launcher runs cleanly from unrelated directory" test "$launcher_rc" -eq 0
fi

# 7. Existing SONAME on libbrulion_platform_ffi.so is preserved (only set when missing)
out_keep="$tmp/out-keep-soname"
keep_rc=0
PATH="$fake_bin:$ORIG_PATH" \
BRULION_BLOOD_LIB="$pre/libbrulion_blood.so" \
BRULION_RUST_FFI_LIB="$pre/libbrulion_platform_ffi_with_soname.so" \
bash "$script" --out "$out_keep" --version "0.58.0-keep" --skip-smoke >"$tmp/keep.out" 2>"$tmp/keep.err" || keep_rc=$?
expect "pack succeeds with pre-existing FFI SONAME" test "$keep_rc" -eq 0
if [[ -s "$out_keep/brulion-native-0.58.0-keep-linux-${arch}.tar.gz" ]]; then
  mkdir -p "$tmp/extracted-keep"
  tar -xzf "$out_keep/brulion-native-0.58.0-keep-linux-${arch}.tar.gz" -C "$tmp/extracted-keep"
  keep_soname="$(elf_tag_values SONAME "$tmp/extracted-keep/brulion-native-0.58.0-keep-linux-${arch}/lib/libbrulion_platform_ffi.so")"
  expect "existing SONAME on libbrulion_platform_ffi.so is preserved" \
    test "$keep_soname" = "libbrulion_custom_ffi.so.1"
fi

# 8. Audit rejects a binary whose DT_NEEDED still embeds /tmp/...
out_raw="$tmp/out-raw-fail"
raw_rc=0
PATH="$fake_bin:$ORIG_PATH" \
FAKE_MESON_LINK_RAW=1 \
BRULION_BLOOD_LIB="$pre/libbrulion_blood.so" \
BRULION_RUST_FFI_LIB="$pre/libbrulion_platform_ffi.so" \
bash "$script" --out "$out_raw" --version "0.58.0-raw" >"$tmp/raw.out" 2>"$tmp/raw.err" || raw_rc=$?
expect "audit fails when brulion-gtk4 records /tmp/... in DT_NEEDED" test "$raw_rc" -ne 0
expect "audit reports offending /tmp/ or NEEDED entry" grep -Eq "DT_NEEDED|NEEDED|/tmp/" "$tmp/raw.err"
expect "no broken tarball left behind when audit fails" \
  test ! -e "$out_raw/brulion-native-0.58.0-raw-linux-${arch}.tar.gz"

# 8b. Audit rejects a stray /tmp/ RUNPATH on libbrulion_platform_ffi.so
cp "$pre/libbrulion_platform_ffi.so" "$tmp/libbrulion_platform_ffi_tmprpath.so"
patchelf --set-rpath "/tmp/stale-build-dir" "$tmp/libbrulion_platform_ffi_tmprpath.so"
out_rpath="$tmp/out-rpath-fail"
rpath_rc=0
PATH="$fake_bin:$ORIG_PATH" \
BRULION_BLOOD_LIB="$pre/libbrulion_blood.so" \
BRULION_RUST_FFI_LIB="$tmp/libbrulion_platform_ffi_tmprpath.so" \
bash "$script" --out "$out_rpath" --version "0.58.0-rpath" >"$tmp/rpath.out" 2>"$tmp/rpath.err" || rpath_rc=$?
expect "audit fails when libbrulion_platform_ffi.so contains /tmp/ RUNPATH" test "$rpath_rc" -ne 0
expect "audit reports forbidden /tmp/ dynamic entry" grep -q "/tmp/" "$tmp/rpath.err"
expect "no broken tarball left behind when RUNPATH audit fails" \
  test ! -e "$out_rpath/brulion-native-0.58.0-rpath-linux-${arch}.tar.gz"

# 9. Missing tool checks (restricted PATH without patchelf / without readelf)
make_filtered_bin() {
  local dest="$1"
  local omit_re="$2"
  mkdir -p "$dest"
  local cmd path
  for cmd in bash sh env sed awk head tail uname mkdir mktemp rm cp mv ln install chmod cat tar du \
    gzip xz zstd readlink dirname basename patchelf readelf llvm-readelf ldd grep egrep timeout \
    gcc cc dpkg-deb dpkg cut tr sort; do
    if [[ "$cmd" =~ ^($omit_re)$ ]]; then
      continue
    fi
    if path=$(command -v "$cmd" 2>/dev/null); then
      ln -sf "$path" "$dest/$cmd"
    fi
  done
}

no_patchelf="$tmp/bin-no-patchelf"
make_filtered_bin "$no_patchelf" "patchelf"
np_rc=0
PATH="$fake_bin:$no_patchelf" \
BRULION_BLOOD_LIB="$pre/libbrulion_blood.so" \
BRULION_RUST_FFI_LIB="$pre/libbrulion_platform_ffi.so" \
bash "$script" --out "$tmp/out-no-patchelf" --version "0.58.0-np" >"$tmp/np.out" 2>"$tmp/np.err" || np_rc=$?
expect "missing patchelf fails non-zero" test "$np_rc" -ne 0
expect "missing patchelf emits clear error message" grep -qi "patchelf" "$tmp/np.err"

no_readelf="$tmp/bin-no-readelf"
make_filtered_bin "$no_readelf" "readelf|llvm-readelf"
nr_rc=0
PATH="$fake_bin:$no_readelf" \
BRULION_BLOOD_LIB="$pre/libbrulion_blood.so" \
BRULION_RUST_FFI_LIB="$pre/libbrulion_platform_ffi.so" \
bash "$script" --out "$tmp/out-no-readelf" --version "0.58.0-nr" >"$tmp/nr.out" 2>"$tmp/nr.err" || nr_rc=$?
expect "missing readelf/llvm-readelf fails non-zero without --skip-smoke" test "$nr_rc" -ne 0
expect "missing readelf emits clear error message" grep -qi "readelf" "$tmp/nr.err"

nr_skip_rc=0
PATH="$fake_bin:$no_readelf" \
BRULION_BLOOD_LIB="$pre/libbrulion_blood.so" \
BRULION_RUST_FFI_LIB="$pre/libbrulion_platform_ffi.so" \
bash "$script" --out "$tmp/out-no-readelf-skip" --version "0.58.0-nr-skip" --skip-smoke \
  >"$tmp/nr-skip.out" 2>"$tmp/nr-skip.err" || nr_skip_rc=$?
if [[ "$nr_skip_rc" -ne 0 ]]; then
  cat "$tmp/nr-skip.err" >&2
fi
expect "--skip-smoke succeeds without readelf in PATH" test "$nr_skip_rc" -eq 0

if [[ "$failed" -ne 0 ]]; then
  printf '\nSUMMARY: %d test(s) failed\n' "$failed" >&2
  exit 1
fi
printf '\nSUMMARY: all tst_native_linux_pack.sh checks passed\n'
