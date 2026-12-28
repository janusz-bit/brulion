#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build and package the native Apple SwiftUI macOS arm64 edition of Brulion
# (BrulionApp + statically linked libbrulion_blood.a + bundled libbrulion_platform_ffi.dylib)
# into Brulion.app, a UDZO DMG, and a tar.gz archive.
#
# Usage:
#   scripts/native-macos-pack.sh [OPTIONS]
#
# Options:
#   --out DIR        Output directory (default: dist-native-macos)
#   --version VER    Bundle/archive version (default: workspace version from rust/Cargo.toml)
#   -h, --help       Show this help text and exit
#
# Environment:
#   BRULION_BLOOD_LIB     Optional path to a prebuilt libbrulion_blood.a (skips blood build)
#   BRULION_RUST_FFI_LIB  Optional path to a prebuilt libbrulion_platform_ffi.dylib (skips cargo build)
#   OUT_DIR               Default output directory when --out is omitted
#   GITHUB_OUTPUT         When set, writes version, app_dir, dmg, tar_gz, and sha256 outputs
#
# Outputs (under OUT_DIR):
#   <OUT_DIR>/Brulion.app
#   <OUT_DIR>/Brulion-Native-<ver>-macos-aarch64.dmg
#   <OUT_DIR>/brulion-native-<ver>-macos-aarch64.tar.gz
#   <OUT_DIR>/SHA256SUMS.txt
set -euo pipefail

caller_pwd=$PWD
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
root=$(cd "$(dirname "$script")/.." && pwd)
swift_dir="$root/blood/native-shells/apple-swiftui"

out_dir_arg=${OUT_DIR:-}
version_arg=""

usage() {
  sed -n '2,25p' "$script" | sed 's/^# \?//'
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out)
      if [[ $# -lt 2 || -z "$2" ]]; then
        echo "native-macos-pack: --out requires a directory argument" >&2
        exit 2
      fi
      out_dir_arg=$2
      shift 2
      ;;
    --out=*)
      out_dir_arg=${1#--out=}
      if [[ -z "$out_dir_arg" ]]; then
        echo "native-macos-pack: --out requires a non-empty directory argument" >&2
        exit 2
      fi
      shift
      ;;
    --version)
      if [[ $# -lt 2 || -z "$2" ]]; then
        echo "native-macos-pack: --version requires a version argument" >&2
        exit 2
      fi
      version_arg=$2
      shift 2
      ;;
    --version=*)
      version_arg=${1#--version=}
      if [[ -z "$version_arg" ]]; then
        echo "native-macos-pack: --version requires a non-empty version argument" >&2
        exit 2
      fi
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "native-macos-pack: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

read_workspace_version() {
  sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' "$root/rust/Cargo.toml" | head -n 1
}

version=${version_arg:-$(read_workspace_version)}
if [[ -z "$version" ]]; then
  echo "native-macos-pack: unable to determine version; pass --version VER" >&2
  exit 2
fi
if [[ ! "$version" =~ ^[A-Za-z0-9._+-]+$ ]]; then
  echo "native-macos-pack: invalid version string '$version' (allowed: A-Za-z0-9._+-)" >&2
  exit 2
fi

if [[ -z "$out_dir_arg" ]]; then
  out_dir="$root/dist-native-macos"
elif [[ "$out_dir_arg" = /* ]]; then
  out_dir=$out_dir_arg
else
  out_dir="$caller_pwd/$out_dir_arg"
fi

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "native-macos-pack: must run on macOS (detected: $(uname -s))" >&2
  exit 1
fi

require_cmd() {
  local cmd=$1
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "native-macos-pack: required command not found: $cmd" >&2
    exit 1
  fi
}

require_cmd swift
require_cmd install_name_tool
require_cmd otool
require_cmd hdiutil
require_cmd tar
require_cmd plutil
require_cmd codesign

if command -v shasum >/dev/null 2>&1; then
  sha256_cmd=(shasum -a 256)
elif command -v sha256sum >/dev/null 2>&1; then
  sha256_cmd=(sha256sum)
else
  echo "native-macos-pack: required command not found: shasum or sha256sum" >&2
  exit 1
fi

stage=$(mktemp -d "${TMPDIR:-/tmp}/brulion-native-macos.XXXXXX")
trap 'rm -rf "$stage"' EXIT

mkdir -p "$stage/lib" "$stage/app" "$stage/dmg" "$out_dir"

# 1. Resolve or build statically linked libbrulion_blood.a
blood_static="$stage/lib/libbrulion_blood.a"
if [[ -n "${BRULION_BLOOD_LIB:-}" ]]; then
  if [[ ! -f "$BRULION_BLOOD_LIB" ]]; then
    echo "native-macos-pack: BRULION_BLOOD_LIB does not exist: $BRULION_BLOOD_LIB" >&2
    exit 1
  fi
  echo "==> Using prebuilt libbrulion_blood.a: $BRULION_BLOOD_LIB"
  cp "$BRULION_BLOOD_LIB" "$blood_static"
else
  require_cmd blood
  echo "==> Building libbrulion_blood.a (staticlib, opt=2)..."
  (
    cd "$root/blood"
    blood pkg fetch
    blood build brulion_cabi --emit staticlib --opt=2 -o "$blood_static"
  )
fi

# 2. Resolve or build audited Rust libbrulion_platform_ffi.dylib
rust_dylib_src=""
if [[ -n "${BRULION_RUST_FFI_LIB:-}" ]]; then
  if [[ ! -f "$BRULION_RUST_FFI_LIB" ]]; then
    echo "native-macos-pack: BRULION_RUST_FFI_LIB does not exist: $BRULION_RUST_FFI_LIB" >&2
    exit 1
  fi
  echo "==> Using prebuilt libbrulion_platform_ffi.dylib: $BRULION_RUST_FFI_LIB"
  rust_dylib_src="$BRULION_RUST_FFI_LIB"
else
  require_cmd cargo
  echo "==> Building audited Rust libbrulion_platform_ffi.dylib (release, locked)..."
  cargo build --release --locked \
    --manifest-path "$root/rust/Cargo.toml" \
    -p brulion-platform-ffi \
    --target-dir "$stage/rust-target"
  rust_dylib_src="$stage/rust-target/release/libbrulion_platform_ffi.dylib"
fi

if [[ ! -f "$rust_dylib_src" ]]; then
  echo "native-macos-pack: expected Rust FFI dylib missing: $rust_dylib_src" >&2
  exit 1
fi

# 3. Build release BrulionApp (macOS arm64) statically linking libbrulion_blood.a
echo "==> Building BrulionApp (release, arm64)..."
bin_dir=""
(
  cd "$swift_dir"
  swift build -c release --arch arm64 -Xlinker -L"$stage/lib"
)
bin_dir=$(cd "$swift_dir" && swift build -c release --arch arm64 -Xlinker -L"$stage/lib" --show-bin-path)
app_exec_src="$bin_dir/BrulionApp"
if [[ ! -x "$app_exec_src" ]]; then
  echo "native-macos-pack: built BrulionApp executable not found at: $app_exec_src" >&2
  exit 1
fi

# 4. Assemble Brulion.app bundle
app_bundle="$stage/app/Brulion.app"
contents_dir="$app_bundle/Contents"
macos_dir="$contents_dir/MacOS"
frameworks_dir="$contents_dir/Frameworks"
resources_dir="$contents_dir/Resources"
mkdir -p "$macos_dir" "$frameworks_dir" "$resources_dir"

cp "$app_exec_src" "$macos_dir/BrulionApp"
chmod 755 "$macos_dir/BrulionApp"

bundled_dylib="$frameworks_dir/libbrulion_platform_ffi.dylib"
cp "$rust_dylib_src" "$bundled_dylib"
chmod 755 "$bundled_dylib"

# 5. Fix install_name and @executable_path/../Frameworks rpath
echo "==> Rewriting install_name and rpath..."
install_name_tool -id "@rpath/libbrulion_platform_ffi.dylib" "$bundled_dylib"
if ! otool -l "$macos_dir/BrulionApp" | grep -q "path @executable_path/../Frameworks "; then
  install_name_tool -add_rpath "@executable_path/../Frameworks" "$macos_dir/BrulionApp"
fi

# 6. Write and validate Info.plist
info_plist="$contents_dir/Info.plist"
cat > "$info_plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Brulion</string>
  <key>CFBundleExecutable</key>
  <string>BrulionApp</string>
  <key>CFBundleIdentifier</key>
  <string>io.github.januszbit.brulion</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleLocalizations</key>
  <array>
    <string>en</string>
    <string>pl</string>
    <string>de</string>
  </array>
  <key>CFBundleName</key>
  <string>Brulion</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${version}</string>
  <key>CFBundleVersion</key>
  <string>${version}</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.productivity</string>
  <key>LSMinimumSystemVersion</key>
  <string>14.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key>
  <true/>
</dict>
</plist>
EOF
plutil -lint "$info_plist"

# 7. Ad-hoc re-sign modified Mach-O binaries for Apple Silicon execution
echo "==> Ad-hoc signing bundled dylib and Brulion.app..."
codesign --force --sign - --timestamp=none "$bundled_dylib"
codesign --force --sign - --timestamp=none "$app_bundle"
codesign --verify --deep --strict "$app_bundle"

# 8. Sanity check bundle layout
[[ -x "$macos_dir/BrulionApp" ]] || { echo "native-macos-pack: missing executable" >&2; exit 1; }
[[ -f "$bundled_dylib" ]] || { echo "native-macos-pack: missing bundled dylib" >&2; exit 1; }
[[ -f "$info_plist" ]] || { echo "native-macos-pack: missing Info.plist" >&2; exit 1; }

# 9. Stage outputs (Brulion.app, DMG, tar.gz, SHA256SUMS.txt)
final_app="$out_dir/Brulion.app"
dmg_name="Brulion-Native-${version}-macos-aarch64.dmg"
tar_name="brulion-native-${version}-macos-aarch64.tar.gz"
dmg_path="$out_dir/$dmg_name"
tar_path="$out_dir/$tar_name"
sums_path="$out_dir/SHA256SUMS.txt"

rm -rf "$final_app" "$dmg_path" "$tar_path" "$sums_path"
cp -R "$app_bundle" "$final_app"

cp -R "$app_bundle" "$stage/dmg/Brulion.app"
ln -s /Applications "$stage/dmg/Applications"

echo "==> Creating $dmg_name..."
hdiutil create \
  -volname "Brulion Native ${version}" \
  -srcfolder "$stage/dmg" \
  -ov \
  -format UDZO \
  "$dmg_path"

echo "==> Creating $tar_name..."
tar -C "$stage/app" -czf "$tar_path" Brulion.app

(
  cd "$out_dir"
  "${sha256_cmd[@]}" "$dmg_name" "$tar_name" > "$sums_path"
)

echo "PASS: Packaged Brulion Native v${version} for macOS arm64:"
echo "  App bundle: $final_app"
echo "  DMG:        $dmg_path"
echo "  Archive:    $tar_path"
echo "  Checksums:  $sums_path"

if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
  {
    echo "version=${version}"
    echo "app_dir=${final_app}"
    echo "dmg=${dmg_path}"
    echo "tar_gz=${tar_path}"
    echo "checksums=${sums_path}"
  } >> "$GITHUB_OUTPUT"
fi
