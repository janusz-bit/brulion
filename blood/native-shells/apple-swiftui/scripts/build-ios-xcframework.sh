#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build and package `BrulionFFI.xcframework` statically linking:
#   - `libbrulion_blood.a` (pure-Blood engine C11 ABI)
#   - `libbrulion_platform_ffi.a` (audited Rust E2EE / App Lock / HostEffect C11 ABI)
#   - `Sources/CBrulionFFI` headers (`brulion_blood_ffi.h`, `brulion_rust_abi.h`) & `module.modulemap`
#
# Supported slices:
#   - ios-arm64            (aarch64-apple-ios)
#   - ios-arm64-simulator  (aarch64-apple-ios-sim)
#   - macos-arm64          (aarch64-apple-darwin, optional via --with-macos)
#
# Usage:
#   blood/native-shells/apple-swiftui/scripts/build-ios-xcframework.sh [OPTIONS]
#
# Options:
#   --out DIR                    Output directory (default: blood/native-shells/apple-swiftui/build)
#   --with-macos                 Also include a macos-arm64 slice in BrulionFFI.xcframework
#   --zip                        Also create BrulionFFI.xcframework.zip alongside the bundle
#   --blood-ios-lib PATH         Prebuilt libbrulion_blood.a for ios-arm64
#   --blood-ios-sim-lib PATH     Prebuilt libbrulion_blood.a for ios-arm64-simulator
#   --blood-macos-lib PATH       Prebuilt libbrulion_blood.a for macos-arm64
#   --rust-ios-lib PATH          Prebuilt libbrulion_platform_ffi.a for ios-arm64
#   --rust-ios-sim-lib PATH      Prebuilt libbrulion_platform_ffi.a for ios-arm64-simulator
#   --rust-macos-lib PATH        Prebuilt libbrulion_platform_ffi.a for macos-arm64
#   -h, --help                   Show this help text and exit
#
# Environment overrides (same precedence as CLI flags, CLI flags win):
#   BRULION_BLOOD_IOS_LIB, BRULION_BLOOD_IOS_SIM_LIB, BRULION_BLOOD_MACOS_LIB
#   BRULION_RUST_IOS_LIB, BRULION_RUST_IOS_SIM_LIB, BRULION_RUST_MACOS_LIB
#   OUT_DIR
#
# Notes for Xcode / SwiftPM consumers:
#   - Set `BRULION_XCFRAMEWORK_PATH=build/BrulionFFI.xcframework` when using Package.swift.
#   - On iOS, `BrulionHybridRouter` resolves audited Rust FFI symbols via `dlsym(RTLD_DEFAULT, ...)`.
#     Keep `-ObjC` / `-all_load` (or `-Wl,-force_load`) enabled on the linked XCFramework binary so
#     the static linker preserves `brulion_ffi_*` and `brulion_session_*` symbols in the app image.
set -euo pipefail

caller_pwd=$PWD
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
swift_dir=$(cd "$(dirname "$script")/.." && pwd)
repo_root=$(cd "$swift_dir/../../.." && pwd)
headers_src="$swift_dir/Sources/CBrulionFFI"

out_dir_arg=${OUT_DIR:-}
with_macos=0
make_zip=0

blood_ios_lib=${BRULION_BLOOD_IOS_LIB:-}
blood_ios_sim_lib=${BRULION_BLOOD_IOS_SIM_LIB:-}
blood_macos_lib=${BRULION_BLOOD_MACOS_LIB:-}
rust_ios_lib=${BRULION_RUST_IOS_LIB:-}
rust_ios_sim_lib=${BRULION_RUST_IOS_SIM_LIB:-}
rust_macos_lib=${BRULION_RUST_MACOS_LIB:-}

usage() {
  sed -n '2,38p' "$script" | sed 's/^# \?//'
}

require_value() {
  local flag=$1
  local val=${2:-}
  if [[ -z "$val" ]]; then
    echo "build-ios-xcframework: $flag requires a non-empty argument" >&2
    exit 2
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out)
      require_value "$1" "${2:-}"
      out_dir_arg=$2
      shift 2
      ;;
    --out=*)
      out_dir_arg=${1#--out=}
      require_value "--out" "$out_dir_arg"
      shift
      ;;
    --with-macos)
      with_macos=1
      shift
      ;;
    --zip)
      make_zip=1
      shift
      ;;
    --blood-ios-lib)
      require_value "$1" "${2:-}"
      blood_ios_lib=$2
      shift 2
      ;;
    --blood-ios-lib=*)
      blood_ios_lib=${1#--blood-ios-lib=}
      require_value "--blood-ios-lib" "$blood_ios_lib"
      shift
      ;;
    --blood-ios-sim-lib)
      require_value "$1" "${2:-}"
      blood_ios_sim_lib=$2
      shift 2
      ;;
    --blood-ios-sim-lib=*)
      blood_ios_sim_lib=${1#--blood-ios-sim-lib=}
      require_value "--blood-ios-sim-lib" "$blood_ios_sim_lib"
      shift
      ;;
    --blood-macos-lib)
      require_value "$1" "${2:-}"
      blood_macos_lib=$2
      shift 2
      ;;
    --blood-macos-lib=*)
      blood_macos_lib=${1#--blood-macos-lib=}
      require_value "--blood-macos-lib" "$blood_macos_lib"
      shift
      ;;
    --rust-ios-lib)
      require_value "$1" "${2:-}"
      rust_ios_lib=$2
      shift 2
      ;;
    --rust-ios-lib=*)
      rust_ios_lib=${1#--rust-ios-lib=}
      require_value "--rust-ios-lib" "$rust_ios_lib"
      shift
      ;;
    --rust-ios-sim-lib)
      require_value "$1" "${2:-}"
      rust_ios_sim_lib=$2
      shift 2
      ;;
    --rust-ios-sim-lib=*)
      rust_ios_sim_lib=${1#--rust-ios-sim-lib=}
      require_value "--rust-ios-sim-lib" "$rust_ios_sim_lib"
      shift
      ;;
    --rust-macos-lib)
      require_value "$1" "${2:-}"
      rust_macos_lib=$2
      shift 2
      ;;
    --rust-macos-lib=*)
      rust_macos_lib=${1#--rust-macos-lib=}
      require_value "--rust-macos-lib" "$rust_macos_lib"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "build-ios-xcframework: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ -z "$out_dir_arg" ]]; then
  out_dir="$swift_dir/build"
elif [[ "$out_dir_arg" = /* ]]; then
  out_dir=$out_dir_arg
else
  out_dir="$caller_pwd/$out_dir_arg"
fi

# Honest prerequisite checks: xcodebuild -create-xcframework & Apple libtool require macOS/Xcode.
if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "build-ios-xcframework: must run on macOS with Xcode installed (detected: $(uname -s))" >&2
  exit 1
fi

require_cmd() {
  local cmd=$1
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "build-ios-xcframework: required command not found: $cmd" >&2
    exit 1
  fi
}

require_cmd xcodebuild
require_cmd libtool
require_cmd lipo
require_cmd nm
require_cmd plutil
if [[ "$make_zip" -eq 1 ]]; then
  require_cmd zip
fi

if command -v shasum >/dev/null 2>&1; then
  sha256_cmd=(shasum -a 256)
elif command -v sha256sum >/dev/null 2>&1; then
  sha256_cmd=(sha256sum)
else
  echo "build-ios-xcframework: required command not found: shasum or sha256sum" >&2
  exit 1
fi

for hdr in brulion_blood_ffi.h brulion_rust_abi.h module.modulemap; do
  if [[ ! -f "$headers_src/$hdr" ]]; then
    echo "build-ios-xcframework: missing required CBrulionFFI file: $headers_src/$hdr" >&2
    exit 1
  fi
done

stage=$(mktemp -d "${TMPDIR:-/tmp}/brulion-ios-xcframework.XXXXXX")
trap 'rm -rf "$stage"' EXIT

mkdir -p "$out_dir" "$stage/slices" "$stage/rust-target"

resolve_blood_slice() {
  local slice_id=$1
  local blood_target=$2
  local prebuilt_path=$3
  local out_path=$4

  if [[ -n "$prebuilt_path" ]]; then
    if [[ ! -f "$prebuilt_path" ]]; then
      echo "build-ios-xcframework: prebuilt Blood staticlib for ${slice_id} not found: $prebuilt_path" >&2
      exit 1
    fi
    echo "==> [${slice_id}] Using prebuilt libbrulion_blood.a: $prebuilt_path"
    cp "$prebuilt_path" "$out_path"
    return
  fi

  require_cmd blood
  echo "==> [${slice_id}] Building libbrulion_blood.a (target=${blood_target}, staticlib, opt=2)..."
  (
    cd "$repo_root/blood"
    blood pkg fetch
    if [[ "$slice_id" == "macos-arm64" ]]; then
      blood build brulion_cabi --emit staticlib --opt=2 -o "$out_path"
    else
      blood build brulion_cabi --emit staticlib --opt=2 --target "$blood_target" -o "$out_path"
    fi
  ) || {
    echo "build-ios-xcframework: failed to compile libbrulion_blood.a for ${slice_id} (target=${blood_target})." >&2
    echo "  If your Blood toolchain does not ship ${blood_target} cross-compilation, supply a prebuilt archive via --blood-*-lib." >&2
    exit 1
  }
}

resolve_rust_slice() {
  local slice_id=$1
  local rust_triple=$2
  local prebuilt_path=$3
  local out_path=$4

  if [[ -n "$prebuilt_path" ]]; then
    if [[ ! -f "$prebuilt_path" ]]; then
      echo "build-ios-xcframework: prebuilt Rust staticlib for ${slice_id} not found: $prebuilt_path" >&2
      exit 1
    fi
    echo "==> [${slice_id}] Using prebuilt libbrulion_platform_ffi.a: $prebuilt_path"
    cp "$prebuilt_path" "$out_path"
    return
  fi

  require_cmd cargo
  if command -v rustup >/dev/null 2>&1; then
    if ! rustup target list --installed | grep -qx "$rust_triple"; then
      echo "build-ios-xcframework: Rust target '$rust_triple' is not installed (run: rustup target add $rust_triple)" >&2
      exit 1
    fi
  fi

  echo "==> [${slice_id}] Building audited Rust libbrulion_platform_ffi.a (target=${rust_triple}, release, locked)..."
  cargo build --release --locked \
    --manifest-path "$repo_root/rust/Cargo.toml" \
    -p brulion-platform-ffi \
    --target "$rust_triple" \
    --target-dir "$stage/rust-target"

  local built="$stage/rust-target/${rust_triple}/release/libbrulion_platform_ffi.a"
  if [[ ! -f "$built" ]]; then
    echo "build-ios-xcframework: expected Rust staticlib missing after build: $built" >&2
    exit 1
  fi
  cp "$built" "$out_path"
}

verify_static_archive() {
  local label=$1
  local archive=$2
  shift 2

  if [[ ! -s "$archive" ]]; then
    echo "build-ios-xcframework: static archive is missing or empty (${label}): $archive" >&2
    exit 1
  fi

  local archs
  archs=$(lipo -info "$archive" 2>&1 || true)
  if [[ "$archs" != *"arm64"* ]]; then
    echo "build-ios-xcframework: archive ${label} does not contain arm64 slice (${archs})" >&2
    exit 1
  fi

  local syms
  syms=$(nm -gU "$archive" 2>/dev/null || true)
  local sym
  for sym in "$@"; do
    if ! grep -qE "(^|[[:space:]])_?${sym}$" <<<"$syms"; then
      echo "build-ios-xcframework: archive ${label} missing required exported C ABI symbol: ${sym}" >&2
      exit 1
    fi
  done
}

prepare_slice() {
  local slice_id=$1
  local blood_target=$2
  local rust_triple=$3
  local blood_prebuilt=$4
  local rust_prebuilt=$5

  local slice_dir="$stage/slices/${slice_id}"
  local hdr_dir="$slice_dir/Headers"
  local blood_a="$slice_dir/libbrulion_blood.a"
  local rust_a="$slice_dir/libbrulion_platform_ffi.a"
  local merged_a="$slice_dir/libbrulion_ffi.a"

  mkdir -p "$hdr_dir"

  resolve_blood_slice "$slice_id" "$blood_target" "$blood_prebuilt" "$blood_a"
  resolve_rust_slice "$slice_id" "$rust_triple" "$rust_prebuilt" "$rust_a"

  verify_static_archive "${slice_id}/libbrulion_blood.a" "$blood_a" \
    brulion_blood_abi_version \
    brulion_blood_session_rpc_call \
    brulion_blood_session_ui_state \
    brulion_blood_i18n_translate

  verify_static_archive "${slice_id}/libbrulion_platform_ffi.a" "$rust_a" \
    brulion_ffi_abi_version \
    brulion_bytes_free \
    brulion_session_rpc_call \
    brulion_session_host_effect

  echo "==> [${slice_id}] Merging libbrulion_blood.a + libbrulion_platform_ffi.a via libtool -static..."
  libtool -static -o "$merged_a" "$blood_a" "$rust_a"

  verify_static_archive "${slice_id}/libbrulion_ffi.a" "$merged_a" \
    brulion_blood_abi_version \
    brulion_ffi_abi_version \
    brulion_session_host_effect

  cp "$headers_src/brulion_blood_ffi.h" "$hdr_dir/brulion_blood_ffi.h"
  cp "$headers_src/brulion_rust_abi.h" "$hdr_dir/brulion_rust_abi.h"
  cat > "$hdr_dir/module.modulemap" <<'EOF'
module CBrulionFFI [system] {
    header "brulion_blood_ffi.h"
    header "brulion_rust_abi.h"
    export *
}
EOF
}

# Build / package required iOS slices: ios-arm64 and ios-arm64-simulator
prepare_slice "ios-arm64" "ios-arm64" "aarch64-apple-ios" "$blood_ios_lib" "$rust_ios_lib"
prepare_slice "ios-arm64-simulator" "ios-arm64-simulator" "aarch64-apple-ios-sim" "$blood_ios_sim_lib" "$rust_ios_sim_lib"

xcf_args=(
  -library "$stage/slices/ios-arm64/libbrulion_ffi.a"
  -headers "$stage/slices/ios-arm64/Headers"
  -library "$stage/slices/ios-arm64-simulator/libbrulion_ffi.a"
  -headers "$stage/slices/ios-arm64-simulator/Headers"
)

if [[ "$with_macos" -eq 1 ]]; then
  prepare_slice "macos-arm64" "macos-arm64" "aarch64-apple-darwin" "$blood_macos_lib" "$rust_macos_lib"
  xcf_args+=(
    -library "$stage/slices/macos-arm64/libbrulion_ffi.a"
    -headers "$stage/slices/macos-arm64/Headers"
  )
fi

xcf_out="$out_dir/BrulionFFI.xcframework"
sums_out="$out_dir/SHA256SUMS.txt"
zip_out="$out_dir/BrulionFFI.xcframework.zip"

rm -rf "$xcf_out" "$sums_out" "$zip_out"

echo "==> Creating BrulionFFI.xcframework..."
xcodebuild -create-xcframework \
  "${xcf_args[@]}" \
  -output "$xcf_out"

if [[ ! -f "$xcf_out/Info.plist" ]]; then
  echo "build-ios-xcframework: BrulionFFI.xcframework missing Info.plist" >&2
  exit 1
fi
plutil -lint "$xcf_out/Info.plist"

if [[ "$make_zip" -eq 1 ]]; then
  echo "==> Archiving BrulionFFI.xcframework.zip..."
  (
    cd "$out_dir"
    zip -qry "BrulionFFI.xcframework.zip" "BrulionFFI.xcframework"
  )
fi

echo "==> Computing and verifying SHA-256 checksums..."
(
  cd "$out_dir"
  files_to_hash=("BrulionFFI.xcframework/Info.plist")
  while IFS= read -r lib_rel; do
    files_to_hash+=("$lib_rel")
  done < <(find "BrulionFFI.xcframework" -type f -name 'libbrulion_ffi.a' | LC_ALL=C sort)
  if [[ "$make_zip" -eq 1 ]]; then
    files_to_hash+=("BrulionFFI.xcframework.zip")
  fi
  "${sha256_cmd[@]}" "${files_to_hash[@]}" > "SHA256SUMS.txt"
  "${sha256_cmd[@]}" -c "SHA256SUMS.txt"
)

echo "PASS: Built and verified BrulionFFI.xcframework:"
echo "  XCFramework: $xcf_out"
echo "  Checksums:   $sums_out"
if [[ "$make_zip" -eq 1 ]]; then
  echo "  Archive:     $zip_out"
fi
