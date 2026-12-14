#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Build a signed Brulion Tauri v2 Android APK (optionally also an AAB).
# Compiles each Android Rust target directly via Cargo once (avoiding Tauri CLI's duplicate
# pre-Gradle + Gradle Rust builds) and invokes Gradle with `-x rustBuild...` so packaging can
# run in parallel across CPU cores and across GitHub Actions matrix runners.
# Idempotent: safe to run again; the generated Android project (src-tauri/gen/android, not
# committed) is created on first use and patched in place.
#
# Usage: scripts/tauri-android-build.sh [--config FILE|JSON ...]
#
# Requirements:
#   - prepare stage: Node + npm, Python 3, Android SDK & NDK
#   - rust stage:    Cargo/Rust with Android target(s), Python 3, Android NDK, prebuilt web/dist
#   - package stage: JDK 17+, Android SDK, Python 3, prebuilt .so libraries & generated project
#   - all (default): all of the above
#
# Environment:
#   ANDROID_HOME (or ANDROID_SDK_ROOT)      Android SDK (required for prepare/package/all)
#   NDK_HOME (or ANDROID_NDK_LATEST_HOME / ANDROID_NDK_HOME)
#                                           Android NDK (default: newest $ANDROID_HOME/ndk/*)
#   BRULION_ANDROID_STAGE                   all (default), prepare, rust, or package
#   BRULION_ANDROID_SKIP_WEB_BUILD=1        reuse existing web/dist/index.html instead of npm build
#   BRULION_ANDROID_EXPORT_PROJECT=1        (rust stage) run Tauri Android codegen and relocate
#                                           Cargo-registry plugins into gen/android/tauri-plugins/
#   BRULION_ANDROID_LIBS_OUT                (rust stage) output dir for built .so files
#                                           (default: dist-android-libs)
#   BRULION_ANDROID_PREBUILT_LIBS           (package stage) dir containing <abi>/*.so files
#                                           (default: dist-android-libs)
#   BRULION_ANDROID_GRADLE_NO_DAEMON=1      pass --no-daemon to ./gradlew (default: reuse daemon)
#   BRULION_ANDROID_PLAY=1                  prefer Google Play upload key (PLAY_UPLOAD_KEYSTORE_*)
#     PLAY_UPLOAD_KEYSTORE_BASE64 (or _PATH/_FILE), PLAY_UPLOAD_KEYSTORE_STORE_PASS,
#     PLAY_UPLOAD_KEYSTORE_KEY_PASS (default: store pass), PLAY_UPLOAD_KEYSTORE_ALIAS
#   ANDROID_KEYSTORE_BASE64                 release keystore, base64 (CI secret), or
#   ANDROID_KEYSTORE_FILE                   path to the release keystore (local builds)
#   ANDROID_KEYSTORE_PASSWORD               store password (required with ANDROID_KEYSTORE_*)
#   ANDROID_KEY_ALIAS                       key alias (required with ANDROID_KEYSTORE_*)
#   ANDROID_KEY_PASSWORD                    key password (default: the store password)
#   QT_ANDROID_KEYSTORE_BASE64              fallback repo release keystore, base64, or
#   QT_ANDROID_KEYSTORE_PATH (or _FILE)     path to the fallback release keystore
#   QT_ANDROID_KEYSTORE_STORE_PASS          store password (required with QT_ANDROID_KEYSTORE_*)
#   QT_ANDROID_KEYSTORE_ALIAS               key alias (required with QT_ANDROID_KEYSTORE_*)
#   QT_ANDROID_KEYSTORE_KEY_PASS            key password (default: the store password)
#     Without a keystore an existing src-tauri/gen/android/keystore.properties is reused, else a
#     throwaway key is generated (the APK installs, but cannot update a differently signed one).
#   BRULION_ANDROID_TARGETS                 subset of "aarch64 armv7 i686 x86_64"
#                                           (default: all 4 when building AAB or universal APK,
#                                           otherwise "aarch64 armv7" for split APKs)
#   BRULION_ANDROID_APK_TARGETS             override targets to package as APKs
#                                           (default: "aarch64 armv7" when BRULION_ANDROID_TARGETS
#                                           is unset, else BRULION_ANDROID_TARGETS)
#   BRULION_ANDROID_SPLIT_ABI               1 (default) = per-ABI APKs (brulion-<ver>-<abi>.apk);
#                                           0 = single multi-ABI APK (brulion-<ver>-tauri.apk)
#   BRULION_ANDROID_AAB=1                   also build a universal Android App Bundle (.aab)
#   BRULION_ANDROID_E2E=1                   (rust, package, all) end-to-end test build for
#                                           tests/android/: compiles with `tauri/devtools` so the
#                                           app's WebView is inspectable over the Chrome DevTools
#                                           Protocol, always signs with the throwaway key (keystore
#                                           secrets are ignored), refuses AAB/Play builds and names
#                                           outputs brulion-<version>-<abi>-e2e.apk. Never set it
#                                           for a release: without it the package stage asserts
#                                           that no packaged library carries WebView debugging.
#
# Output: dist-android-tauri/brulion-<version>-<abi>.apk (or -tauri.apk when SPLIT_ABI=0)
# (+ brulion-<version>-tauri.aab when BRULION_ANDROID_AAB=1; -e2e.apk when BRULION_ANDROID_E2E=1). On GitHub Actions the paths
# and metadata are also written to $GITHUB_OUTPUT as `version`, `apk`, `apks`, `aab` and `signing`.
#
# versionCode: every ABI's APK has its own, (major*1000000 + minor*1000 + patch) * 10 + the ABI's
# digit (1 armeabi-v7a, 2 arm64-v8a, 3 x86, 4 x86_64; 0 the multi-ABI -tauri.apk and the .aab), so
# the APKs of one release can stand side by side in an F-Droid repository (scripts/fdroid-repo.sh)
# and each updates any earlier release. scripts/tauri-android-helpers.py derives the codes
# (write-metadata, in the prepare stage) and gives them to the Gradle project's ABI flavors
# (patch-version-codes); the package stage checks each APK's manifest against them.
set -euo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

GEN=src-tauri/gen/android
OUT_DIR=dist-android-tauri
LIBS_OUT=${BRULION_ANDROID_LIBS_OUT:-dist-android-libs}
PREBUILT_LIBS=${BRULION_ANDROID_PREBUILT_LIBS:-dist-android-libs}
KS_PROPS=$GEN/keystore.properties
THROWAWAY_KS=$GEN/brulion-throwaway.jks
HELPERS=scripts/tauri-android-helpers.py

work=""
cleanup() {
  if [[ -n $work && -d $work ]]; then
    rm -rf "$work"
  fi
}
trap cleanup EXIT

info() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
warn() {
  # $1 = title, $2 = details (one line each, shown as a GitHub annotation in CI)
  if [[ -n ${GITHUB_ACTIONS:-} ]]; then echo "::warning title=$1::$2"; fi
  printf '\n\033[1;33m!!! WARNING: %s\033[0m\n\033[33m!!! %s\033[0m\n\n' "$1" "$2" >&2
}
die() {
  if [[ -n ${GITHUB_ACTIONS:-} ]]; then echo "::error::$*"; fi
  printf '\033[1;31merror:\033[0m %s\n' "$*" >&2
  exit 1
}

config_overlays=()
while (($# > 0)); do
  case $1 in
    -h | --help)
      awk 'NR > 2 && /^#/ { sub(/^# ?/, ""); print; next } NR > 2 { exit }' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    -c | --config)
      (($# >= 2)) || die "$1 requires a JSON string or file path"
      config_overlays+=("$2")
      shift 2
      ;;
    --config=*)
      config_overlays+=("${1#--config=}")
      shift
      ;;
    *)
      die "unknown argument '$1' (supported: --config FILE|JSON)"
      ;;
  esac
done

STAGE=${BRULION_ANDROID_STAGE:-all}
case $STAGE in
  all | prepare | rust | package) ;;
  *) die "unknown BRULION_ANDROID_STAGE '$STAGE' (expected: all, prepare, rust, package)" ;;
esac

# --- target mapping (matching cargo-mobile2 / Tauri v2) --------------------------------------

target_triple() {
  case $1 in
    aarch64) echo aarch64-linux-android ;;
    armv7) echo armv7-linux-androideabi ;;
    i686) echo i686-linux-android ;;
    x86_64) echo x86_64-linux-android ;;
    *) die "unknown Android target '$1' (expected: aarch64, armv7, i686, x86_64)" ;;
  esac
}

target_clang_triple() {
  case $1 in
    armv7) echo armv7a-linux-androideabi ;;
    *) target_triple "$1" ;;
  esac
}

target_sysroot_triple() {
  case $1 in
    armv7) echo arm-linux-androideabi ;;
    *) target_triple "$1" ;;
  esac
}

target_abi() {
  case $1 in
    aarch64) echo arm64-v8a ;;
    armv7) echo armeabi-v7a ;;
    i686) echo x86 ;;
    x86_64) echo x86_64 ;;
    *) die "unknown Android target '$1'" ;;
  esac
}

target_arch() {
  case $1 in
    aarch64) echo arm64 ;;
    armv7) echo arm ;;
    i686) echo x86 ;;
    x86_64) echo x86_64 ;;
    *) die "unknown Android target '$1'" ;;
  esac
}

target_gradle_arch() {
  case $1 in
    aarch64) echo Arm64 ;;
    armv7) echo Arm ;;
    i686) echo X86 ;;
    x86_64) echo X86_64 ;;
    *) die "unknown Android target '$1'" ;;
  esac
}

target_is_64bit() {
  case $1 in
    aarch64 | x86_64) echo 1 ;;
    *) echo 0 ;;
  esac
}

join_by() {
  local IFS=$1
  shift
  echo "$*"
}

# --- metadata & prerequisites ----------------------------------------------------------------

command -v python3 >/dev/null || die "python3 is not installed"

eval "$(python3 - <<'PY'
import json, shlex, tomllib
conf = json.load(open("src-tauri/tauri.conf.json", encoding="utf-8"))
cargo = tomllib.load(open("src-tauri/Cargo.toml", "rb"))
version = conf.get("version", "")
identifier = conf.get("identifier", "")
min_sdk = conf.get("bundle", {}).get("android", {}).get("minSdkVersion", 24)
lib_name = cargo.get("lib", {}).get("name", "brulion_lib")
print(f"VERSION={shlex.quote(str(version))}")
print(f"APP_IDENTIFIER={shlex.quote(str(identifier))}")
print(f"MIN_SDK={shlex.quote(str(min_sdk))}")
print(f"LIB_NAME={shlex.quote(str(lib_name))}")
PY
)"
[[ -n $VERSION ]] || die "could not read version from src-tauri/tauri.conf.json"
[[ -n $APP_IDENTIFIER ]] || die "could not read identifier from src-tauri/tauri.conf.json"

split_abi=${BRULION_ANDROID_SPLIT_ABI:-1}
build_aab=${BRULION_ANDROID_AAB:-0}
e2e=${BRULION_ANDROID_E2E:-0}
case $e2e in
  0 | 1) ;;
  *) die "BRULION_ANDROID_E2E must be 0 or 1, not '$e2e'" ;;
esac
if [[ $e2e == 1 ]]; then
  [[ $build_aab != 1 ]] || die "BRULION_ANDROID_E2E=1 builds test APKs only (unset BRULION_ANDROID_AAB)"
  [[ ${BRULION_ANDROID_PLAY:-0} != 1 ]] || die "BRULION_ANDROID_E2E=1 cannot be combined with BRULION_ANDROID_PLAY=1"
fi
# Cargo features of the Android library: the E2E build adds tauri/devtools (WebView debugging).
cargo_features=tauri/custom-protocol
webview_debugging=forbid
apk_suffix=""
if [[ $e2e == 1 ]]; then
  cargo_features+=,tauri/devtools
  webview_debugging=require
  apk_suffix=-e2e
fi

aab_targets=()
apk_targets=()
if [[ -n ${BRULION_ANDROID_TARGETS:-} ]]; then
  read -r -a aab_targets <<<"$BRULION_ANDROID_TARGETS"
  apk_targets=("${aab_targets[@]}")
else
  aab_targets=(aarch64 armv7 i686 x86_64)
  if [[ $split_abi == 1 ]]; then
    apk_targets=(aarch64 armv7)
  else
    apk_targets=(aarch64 armv7 i686 x86_64)
  fi
fi

if [[ -n ${BRULION_ANDROID_APK_TARGETS:-} ]]; then
  read -r -a apk_targets <<<"$BRULION_ANDROID_APK_TARGETS"
fi

compile_targets=()
add_unique_target() {
  local t=$1
  target_triple "$t" >/dev/null
  local existing
  for existing in "${compile_targets[@]}"; do
    [[ $existing == "$t" ]] && return 0
  done
  compile_targets+=("$t")
}

for target in "${apk_targets[@]}"; do
  add_unique_target "$target"
done
if [[ $build_aab == 1 ]]; then
  for target in "${aab_targets[@]}"; do
    add_unique_target "$target"
  done
fi

resolve_android_home() {
  export ANDROID_HOME=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
  [[ -n $ANDROID_HOME && -d $ANDROID_HOME ]] || die "set ANDROID_HOME to the Android SDK directory"
}

resolve_ndk_home() {
  if [[ -z ${NDK_HOME:-} ]]; then
    if [[ -n ${ANDROID_NDK_LATEST_HOME:-} && -f ${ANDROID_NDK_LATEST_HOME}/source.properties ]]; then
      NDK_HOME=$ANDROID_NDK_LATEST_HOME
    elif [[ -n ${ANDROID_NDK_HOME:-} && -f ${ANDROID_NDK_HOME}/source.properties ]]; then
      NDK_HOME=$ANDROID_NDK_HOME
    elif [[ -n ${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}} ]]; then
      local sdk=${ANDROID_HOME:-$ANDROID_SDK_ROOT}
      NDK_HOME=$(find "$sdk/ndk" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | sort -V | tail -n 1 || true)
    fi
  fi
  [[ -n ${NDK_HOME:-} && -f $NDK_HOME/source.properties ]] ||
    die "Android NDK not found: install one (sdkmanager \"ndk;27.2.12479018\") and set NDK_HOME"
  export NDK_HOME
  export ANDROID_NDK_HOME=$NDK_HOME

  NDK_PREBUILT=$(find "$NDK_HOME/toolchains/llvm/prebuilt" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | head -n 1 || true)
  [[ -n $NDK_PREBUILT && -d $NDK_PREBUILT/bin ]] ||
    die "Android NDK LLVM prebuilt directory not found under $NDK_HOME/toolchains/llvm/prebuilt"
  NDK_BIN=$NDK_PREBUILT/bin
  NDK_SYSROOT=$NDK_PREBUILT/sysroot
  LLVM_READELF=$NDK_BIN/llvm-readelf
  [[ -x $LLVM_READELF ]] || die "llvm-readelf not found at $LLVM_READELF"
}

config_overlay_args=()
if ((${#config_overlays[@]} > 0)); then
  for ov in "${config_overlays[@]}"; do
    config_overlay_args+=(--config "$ov")
  done
fi

# --- stage: prepare --------------------------------------------------------------------------

run_prepare() {
  command -v node >/dev/null || die "node is not installed"
  command -v npm >/dev/null || die "npm is not installed"
  resolve_android_home
  resolve_ndk_home

  info "Brulion $VERSION for Android / Tauri v2 — prepare (SDK $ANDROID_HOME, NDK $NDK_HOME)"

  if [[ ${BRULION_ANDROID_SKIP_WEB_BUILD:-0} != 1 ]]; then
    if [[ ! -d web/node_modules ]]; then
      info "Installing web dependencies (web/node_modules)"
      npm --prefix web ci
    fi
    info "Building web frontend (web/dist, TAURI_ENV_PLATFORM=android)"
    TAURI_ENV_PLATFORM=android npm --prefix web run build
  fi
  [[ -f web/dist/index.html ]] || die "web build did not produce web/dist/index.html"

  local tauri_bin=""
  local tauri_cmd=()
  if [[ -x $ROOT/web/node_modules/.bin/tauri ]]; then
    tauri_bin=$ROOT/web/node_modules/.bin/tauri
  else
    command -v npx >/dev/null || die "npx is not installed (and web/node_modules/.bin/tauri not found)"
    info "Resolving Tauri v2 CLI via npx (@tauri-apps/cli@2)"
    local resolved_tauri
    resolved_tauri=$(npx --yes --package=@tauri-apps/cli@2 -- sh -c 'command -v tauri' | tail -n 1 || true)
    if [[ -n $resolved_tauri && -x $resolved_tauri ]]; then
      tauri_bin=$resolved_tauri
    fi
  fi

  if [[ -n $tauri_bin ]]; then
    # Clear npm_execpath/package-manager env vars so `tauri android init` records the direct
    # Node entry script rather than `npm run -- tauri` (there is no root package.json).
    tauri_cmd=(env -u npm_execpath -u npm_config_user_agent -u PNPM_PACKAGE_NAME "$tauri_bin")
    info "Using Tauri CLI: $tauri_bin"
  else
    tauri_cmd=(npx --yes @tauri-apps/cli@2)
    info "Using Tauri CLI: npx --yes @tauri-apps/cli@2"
  fi

  if [[ ! -f $GEN/app/build.gradle.kts ]]; then
    info "Generating the Android project ($GEN)"
    "${tauri_cmd[@]}" android init --ci --skip-targets-install
  else
    info "Reusing the existing Android project ($GEN)"
  fi
  [[ -f $GEN/app/build.gradle.kts ]] || die "tauri android init did not create $GEN/app/build.gradle.kts"

  # Keep BuildTask.kt runnable from Android Studio when there is no root package.json.
  local build_task_kt=$GEN/buildSrc/src/main/kotlin/BuildTask.kt
  if [[ -f $build_task_kt && -n $tauri_bin && ! -f $ROOT/package.json ]]; then
    local node_bin
    node_bin=$(command -v node)
    python3 - "$build_task_kt" "$node_bin" "$tauri_bin" <<'PY'
import re
import sys
from pathlib import Path

path = Path(sys.argv[1])
node_bin = sys.argv[2]
tauri_bin = sys.argv[3]
src = path.read_text(encoding="utf-8")


def kt_str(val: str) -> str:
    return '"' + val.replace("\\", "\\\\").replace('"', '\\"').replace("$", "\\$") + '"'


exec_re = re.compile(r'^(?P<ind>[ \t]*)val executable = .*?;?[ \t]*$', re.M)
args_re = re.compile(r'^(?P<ind>[ \t]*)val args = listOf\(.*?\);?[ \t]*$', re.M)
m_exec = exec_re.search(src)
m_args = args_re.search(src)
if m_exec and m_args:
    new_exec = f'{m_exec.group("ind")}val executable = {kt_str(node_bin)};'
    new_args = f'{m_args.group("ind")}val args = listOf({kt_str(tauri_bin)}, "android", "android-studio-script");'
    updated = exec_re.sub(lambda _: new_exec, src, count=1)
    updated = args_re.sub(lambda _: new_args, updated, count=1)
    if updated != src:
        path.write_text(updated, encoding="utf-8")
        print(f"{path}: configured BuildTask.kt to invoke {node_bin} {tauri_bin}")
PY
  fi

  [[ -f assets/logo-1024.png ]] || die "assets/logo-1024.png not found"
  info "Generating launcher icons from assets/logo-1024.png"
  work=$(mktemp -d)
  local icon_bg
  icon_bg=$(sed -n 's:.*<color name="ic_launcher_background">\(#[0-9A-Fa-f]*\)</color>.*:\1:p' \
    src-tauri/icons/android/values/ic_launcher_background.xml 2>/dev/null || true)
  "${tauri_cmd[@]}" icon assets/logo-1024.png --ios-color "${icon_bg:-#283045}" -o "$work/icons" >/dev/null
  [[ -d $work/icons/android ]] || die "tauri icon did not produce Android icons"
  cp -R "$work/icons/android/." "$GEN/app/src/main/res/"

  info "Writing Android metadata (tauri.properties & assets/tauri.conf.json)"
  python3 "$HELPERS" write-metadata --gen-dir "$GEN" ${config_overlay_args[@]+"${config_overlay_args[@]}"}
}

# --- stage: rust -----------------------------------------------------------------------------

run_rust() {
  command -v cargo >/dev/null || die "cargo is not installed"
  resolve_ndk_home
  [[ -f web/dist/index.html ]] || die "web/dist/index.html not found (run prepare or build web frontend first)"

  info "Brulion $VERSION for Android / Tauri v2 — rust targets: ${compile_targets[*]} (NDK $NDK_HOME)"

  # Pin the Rust toolchain to src-tauri/rust-toolchain.toml even when invoked from repo root.
  if command -v rustup >/dev/null; then
    if [[ -z ${RUSTUP_TOOLCHAIN:-} && -f src-tauri/rust-toolchain.toml ]]; then
      local toolchain_channel
      toolchain_channel=$(sed -nE 's/^channel *= *"([^"]+)".*/\1/p' src-tauri/rust-toolchain.toml | head -n 1)
      if [[ -n $toolchain_channel ]]; then
        export RUSTUP_TOOLCHAIN=$toolchain_channel
      fi
    fi
    local installed_targets missing_targets=() rt
    installed_targets=$(cd src-tauri && rustup target list --installed)
    for target in "${compile_targets[@]}"; do
      rt=$(target_triple "$target")
      if ! grep -qx "$rt" <<<"$installed_targets"; then
        missing_targets+=("$rt")
      fi
    done
    if ((${#missing_targets[@]} > 0)); then
      info "Installing missing Rust Android targets: ${missing_targets[*]}"
      (cd src-tauri && rustup target add "${missing_targets[@]}")
    fi
  fi

  local merged_override=""
  if ((${#config_overlays[@]} > 0)); then
    merged_override=$(python3 "$HELPERS" merge-overlays "${config_overlay_args[@]}")
  fi

  local want_codegen=0
  if [[ $STAGE == all || ${BRULION_ANDROID_EXPORT_PROJECT:-0} == 1 ]]; then
    want_codegen=1
    [[ -f $GEN/app/build.gradle.kts ]] ||
      die "$GEN/app/build.gradle.kts missing (run prepare before rust with codegen)"
  fi

  if [[ $STAGE == rust ]]; then
    rm -rf "$LIBS_OUT"
    mkdir -p "$LIBS_OUT"
  fi

  local did_codegen=0
  local target rt clang_triple sysroot_triple abi is64
  for target in "${compile_targets[@]}"; do
    rt=$(target_triple "$target")
    clang_triple=$(target_clang_triple "$target")
    sysroot_triple=$(target_sysroot_triple "$target")
    abi=$(target_abi "$target")
    is64=$(target_is_64bit "$target")

    local cc="$NDK_BIN/${clang_triple}${MIN_SDK}-clang"
    local cxx="$NDK_BIN/${clang_triple}${MIN_SDK}-clang++"
    local ar="$NDK_BIN/llvm-ar"
    [[ -x $cc ]] || die "NDK clang not found at $cc"
    [[ -x $cxx ]] || die "NDK clang++ not found at $cxx"
    [[ -x $ar ]] || die "NDK llvm-ar not found at $ar"

    local triple_under=${rt//-/_}
    local triple_upper=${triple_under^^}
    local rustflags_var="CARGO_TARGET_${triple_upper}_RUSTFLAGS"
    local flags="${!rustflags_var:-}"
    local req_flag
    for req_flag in "-C link-arg=-landroid" "-C link-arg=-llog" "-C link-arg=-lOpenSLES" "-C link-arg=-Wl,--icf=safe"; do
      if [[ $flags != *"$req_flag"* ]]; then
        flags="${flags:+$flags }$req_flag"
      fi
    done
    if [[ $is64 == 1 && $flags != *"max-page-size="* ]]; then
      flags="$flags -C link-arg=-Wl,-z,max-page-size=16384"
    fi

    local cargo_env=()
    if [[ $want_codegen == 1 && $did_codegen == 0 ]]; then
      local generated_dir="$ROOT/$GEN/app/src/main/java/${APP_IDENTIFIER//./\/}/generated"
      mkdir -p "$generated_dir"
      cargo_env+=(
        "TAURI_ANDROID_PROJECT_PATH=$ROOT/$GEN"
        "WRY_ANDROID_KOTLIN_FILES_OUT_DIR=$generated_dir"
      )
      did_codegen=1
    else
      # `-u` options must precede NAME=VALUE arguments for `env`.
      cargo_env+=(-u TAURI_ANDROID_PROJECT_PATH -u WRY_ANDROID_KOTLIN_FILES_OUT_DIR)
    fi

    cargo_env+=(
      "ANDROID_NATIVE_API_LEVEL=$MIN_SDK"
      "TARGET_CC=$cc"
      "TARGET_CXX=$cxx"
      "TARGET_AR=$ar"
      "CC_${triple_under}=$cc"
      "CXX_${triple_under}=$cxx"
      "AR_${triple_under}=$ar"
      "CARGO_TARGET_${triple_upper}_LINKER=$cc"
      "${rustflags_var}=$flags"
      "WRY_ANDROID_PACKAGE=$APP_IDENTIFIER"
      "TAURI_ANDROID_PACKAGE_UNESCAPED=$APP_IDENTIFIER"
      "WRY_ANDROID_LIBRARY=$LIB_NAME"
    )
    if [[ -n $merged_override ]]; then
      cargo_env+=("TAURI_CONFIG=$merged_override")
    fi

    info "Compiling Rust library for $target ($rt, ABI $abi)"
    env "${cargo_env[@]}" cargo build \
      --manifest-path src-tauri/Cargo.toml \
      --locked \
      --release \
      --lib \
      --target "$rt" \
      --features "$cargo_features"

    local so_path="src-tauri/target/$rt/release/lib${LIB_NAME}.so"
    [[ -f $so_path ]] || die "Cargo build did not produce $so_path"

    # Capture llvm-readelf output before grepping so `grep -q` closing stdin does not trigger
    # SIGPIPE (141) under `set -o pipefail`.
    local dyn_syms dyn_section
    dyn_syms=$("$LLVM_READELF" --dyn-syms --wide "$so_path")
    if ! grep -Fq "Java_app_tauri_plugin_PluginManager_handlePluginResponse" <<<"$dyn_syms"; then
      die "$so_path is missing Tauri mobile entry-point JNI symbols"
    fi

    # wry names `setWebContentsDebuggingEnabled` only when built with devtools (see
    # scripts/tauri-android-helpers.py, verify-package): fail early rather than at packaging.
    if grep -aqF setWebContentsDebuggingEnabled "$so_path"; then
      [[ $e2e == 1 ]] || die "$so_path has WebView debugging compiled in, but this is not an E2E build"
    else
      [[ $e2e == 0 ]] || die "$so_path lacks WebView debugging (BRULION_ANDROID_E2E=1 needs tauri/devtools)"
    fi

    local cxx_shared=""
    dyn_section=$("$LLVM_READELF" -d "$so_path")
    if grep -Fq "[libc++_shared.so]" <<<"$dyn_section"; then
      cxx_shared="$NDK_SYSROOT/usr/lib/$sysroot_triple/libc++_shared.so"
      [[ -f $cxx_shared ]] || die "$so_path requires libc++_shared.so, but $cxx_shared was not found"
    fi

    if [[ $STAGE == rust ]]; then
      mkdir -p "$LIBS_OUT/$abi"
      cp "$so_path" "$LIBS_OUT/$abi/lib${LIB_NAME}.so"
      if [[ -n $cxx_shared ]]; then
        cp "$cxx_shared" "$LIBS_OUT/$abi/libc++_shared.so"
        if [[ -x $NDK_BIN/llvm-strip ]]; then
          "$NDK_BIN/llvm-strip" --strip-unneeded "$LIBS_OUT/$abi/libc++_shared.so"
        fi
      fi
      ls -lh "$LIBS_OUT/$abi/"
    fi
  done

  if [[ $STAGE == rust && ${BRULION_ANDROID_EXPORT_PROJECT:-0} == 1 ]]; then
    info "Relocating Android Gradle plugin paths for portable CI packaging"
    python3 "$HELPERS" relocate-plugins \
      --gen-dir "$GEN" \
      --repo-root "$ROOT" \
      --app-identifier "$APP_IDENTIFIER"
  fi
}

# --- stage: package --------------------------------------------------------------------------

stage_jnilibs() {
  local jni_root="$GEN/app/src/main/jniLibs"
  rm -rf "$jni_root"

  local target rt sysroot_triple abi
  for target in "${compile_targets[@]}"; do
    rt=$(target_triple "$target")
    sysroot_triple=$(target_sysroot_triple "$target")
    abi=$(target_abi "$target")
    mkdir -p "$jni_root/$abi"

    if [[ $STAGE == package ]]; then
      local src_dir="$PREBUILT_LIBS/$abi"
      [[ -f $src_dir/lib${LIB_NAME}.so ]] ||
        die "missing prebuilt library $src_dir/lib${LIB_NAME}.so for target $target"
      local f
      for f in "$src_dir"/*.so; do
        [[ -f $f ]] || continue
        ln -sf "$(cd -- "$(dirname -- "$f")" && pwd)/$(basename -- "$f")" "$jni_root/$abi/$(basename -- "$f")"
      done
    else
      local so_path="$ROOT/src-tauri/target/$rt/release/lib${LIB_NAME}.so"
      [[ -f $so_path ]] || die "missing compiled library $so_path"
      ln -sf "$so_path" "$jni_root/$abi/lib${LIB_NAME}.so"
      local dyn_section
      dyn_section=$("$LLVM_READELF" -d "$so_path")
      if grep -Fq "[libc++_shared.so]" <<<"$dyn_section"; then
        local cxx_shared="$NDK_SYSROOT/usr/lib/$sysroot_triple/libc++_shared.so"
        [[ -f $cxx_shared ]] || die "missing NDK libc++_shared.so at $cxx_shared"
        cp "$cxx_shared" "$jni_root/$abi/libc++_shared.so"
        if [[ -x $NDK_BIN/llvm-strip ]]; then
          "$NDK_BIN/llvm-strip" --strip-unneeded "$jni_root/$abi/libc++_shared.so"
        fi
      fi
    fi
  done
}

configure_signing() {
  local keytool_bin
  keytool_bin=$(command -v keytool || true)
  if [[ -z $keytool_bin && -n ${JAVA_HOME:-} && -x $JAVA_HOME/bin/keytool ]]; then
    keytool_bin=$JAVA_HOME/bin/keytool
  fi

  write_properties() { # <keystore> <alias> <store_pass> <key_pass>
    ANDROID_KEYSTORE_PASSWORD=$3 ANDROID_KEY_PASSWORD=$4 \
      python3 scripts/tauri-android-signing.py properties --out "$KS_PROPS" --store-file "$1" --key-alias "$2"
  }

  info "Configuring release signing"
  SIGNING=release
  local ks_source="" ks_base64="" ks_file="" ks_store_pass="" ks_key_pass="" ks_alias=""

  if [[ $e2e == 1 ]]; then
    # A test build never touches release keys: drop them and any non-throwaway signing config.
    unset ANDROID_KEYSTORE_BASE64 ANDROID_KEYSTORE_FILE QT_ANDROID_KEYSTORE_BASE64 \
      QT_ANDROID_KEYSTORE_PATH QT_ANDROID_KEYSTORE_FILE PLAY_UPLOAD_KEYSTORE_BASE64 \
      PLAY_UPLOAD_KEYSTORE_PATH PLAY_UPLOAD_KEYSTORE_FILE
    if [[ -f $KS_PROPS ]] && ! grep -q 'brulion-throwaway' "$KS_PROPS"; then
      echo "E2E build: ignoring the release signing config in $KS_PROPS"
      rm -f "$KS_PROPS"
    fi
  fi

  if [[ ${BRULION_ANDROID_PLAY:-0} == 1 ]] &&
    [[ -n ${PLAY_UPLOAD_KEYSTORE_BASE64:-} || -n ${PLAY_UPLOAD_KEYSTORE_PATH:-} || -n ${PLAY_UPLOAD_KEYSTORE_FILE:-} ]]; then
    ks_source="PLAY_UPLOAD_KEYSTORE_*"
    ks_base64=${PLAY_UPLOAD_KEYSTORE_BASE64:-}
    ks_file=${PLAY_UPLOAD_KEYSTORE_PATH:-${PLAY_UPLOAD_KEYSTORE_FILE:-}}
    ks_store_pass=${PLAY_UPLOAD_KEYSTORE_STORE_PASS:-}
    ks_key_pass=${PLAY_UPLOAD_KEYSTORE_KEY_PASS:-$ks_store_pass}
    ks_alias=${PLAY_UPLOAD_KEYSTORE_ALIAS:-}
    [[ -n $ks_store_pass ]] || die "PLAY_UPLOAD_KEYSTORE_STORE_PASS is required with a Play upload keystore"
    [[ -n $ks_alias ]] || die "PLAY_UPLOAD_KEYSTORE_ALIAS is required with a Play upload keystore"
  elif [[ -n ${ANDROID_KEYSTORE_BASE64:-} || -n ${ANDROID_KEYSTORE_FILE:-} ]]; then
    ks_source="ANDROID_KEYSTORE_*"
    ks_base64=${ANDROID_KEYSTORE_BASE64:-}
    ks_file=${ANDROID_KEYSTORE_FILE:-}
    ks_store_pass=${ANDROID_KEYSTORE_PASSWORD:-}
    ks_key_pass=${ANDROID_KEY_PASSWORD:-$ks_store_pass}
    ks_alias=${ANDROID_KEY_ALIAS:-}
    [[ -n $ks_store_pass ]] || die "ANDROID_KEYSTORE_PASSWORD is required with a release keystore"
    [[ -n $ks_alias ]] || die "ANDROID_KEY_ALIAS is required with a release keystore"
  elif [[ -n ${QT_ANDROID_KEYSTORE_BASE64:-} || -n ${QT_ANDROID_KEYSTORE_PATH:-} || -n ${QT_ANDROID_KEYSTORE_FILE:-} ]]; then
    ks_source="QT_ANDROID_KEYSTORE_*"
    ks_base64=${QT_ANDROID_KEYSTORE_BASE64:-}
    ks_file=${QT_ANDROID_KEYSTORE_PATH:-${QT_ANDROID_KEYSTORE_FILE:-}}
    ks_store_pass=${QT_ANDROID_KEYSTORE_STORE_PASS:-}
    ks_key_pass=${QT_ANDROID_KEYSTORE_KEY_PASS:-$ks_store_pass}
    ks_alias=${QT_ANDROID_KEYSTORE_ALIAS:-}
    [[ -n $ks_store_pass ]] || die "QT_ANDROID_KEYSTORE_STORE_PASS is required with QT_ANDROID_KEYSTORE_*"
    [[ -n $ks_alias ]] || die "QT_ANDROID_KEYSTORE_ALIAS is required with QT_ANDROID_KEYSTORE_*"
  fi

  if [[ -n $ks_source ]]; then
    echo "Signing with $ks_source"
    local keystore
    if [[ -n $ks_base64 ]]; then
      keystore=${RUNNER_TEMP:-$ROOT/$GEN}/brulion-release.jks
      (
        umask 077
        rm -f "$keystore"
        printf '%s' "$ks_base64" | tr -d ' \t\r\n' | base64 --decode >"$keystore"
      ) || die "$ks_source base64 keystore is not valid base64"
    else
      [[ -f $ks_file ]] || die "keystore file '$ks_file' ($ks_source) does not exist"
      keystore=$(cd -- "$(dirname -- "$ks_file")" && pwd)/$(basename -- "$ks_file")
    fi
    if [[ -n $keytool_bin ]]; then
      local out
      if ! out=$(ANDROID_KEYSTORE_PASSWORD=$ks_store_pass "$keytool_bin" -list -keystore "$keystore" \
        -storepass:env ANDROID_KEYSTORE_PASSWORD -alias "$ks_alias" 2>&1); then
        printf '%s\n' "$out" >&2
        die "cannot open key '$ks_alias' in the release keystore from $ks_source (wrong password or alias?)"
      fi
    fi
    write_properties "$keystore" "$ks_alias" "$ks_store_pass" "$ks_key_pass"
  elif [[ -f $KS_PROPS ]]; then
    echo "Using the existing $KS_PROPS"
    if grep -q 'brulion-throwaway' "$KS_PROPS"; then SIGNING=throwaway; fi
  else
    [[ -n $keytool_bin ]] || die "keytool (from a JDK) is needed to create a signing key"
    info "No release keystore given: generating a throwaway signing key"
    rm -f "$THROWAWAY_KS"
    local throwaway_pass
    throwaway_pass=$(od -An -tx1 -N24 /dev/urandom | tr -d ' \n')
    ANDROID_KEYSTORE_PASSWORD=$throwaway_pass "$keytool_bin" -genkeypair -noprompt \
      -keystore "$THROWAWAY_KS" -storetype PKCS12 \
      -storepass:env ANDROID_KEYSTORE_PASSWORD -keypass:env ANDROID_KEYSTORE_PASSWORD \
      -alias brulion-throwaway -keyalg RSA -keysize 2048 -validity 10000 \
      -dname "CN=Brulion unofficial build, O=Throwaway key" >/dev/null 2>&1 ||
      die "keytool could not create $THROWAWAY_KS"
    write_properties "$ROOT/$THROWAWAY_KS" brulion-throwaway "$throwaway_pass" ""
    unset throwaway_pass
    SIGNING=throwaway
  fi

  # Clear raw secret env vars now that keystore.properties (mode 600) has been written.
  unset ks_base64 ks_store_pass ks_key_pass \
    ANDROID_KEYSTORE_BASE64 ANDROID_KEYSTORE_PASSWORD ANDROID_KEY_PASSWORD \
    QT_ANDROID_KEYSTORE_BASE64 QT_ANDROID_KEYSTORE_STORE_PASS QT_ANDROID_KEYSTORE_KEY_PASS \
    PLAY_UPLOAD_KEYSTORE_BASE64 PLAY_UPLOAD_KEYSTORE_STORE_PASS PLAY_UPLOAD_KEYSTORE_KEY_PASS

  if [[ $SIGNING == throwaway && $e2e == 1 ]]; then
    echo "E2E build: signed with the throwaway key"
  elif [[ $SIGNING == throwaway ]]; then
    warn "APK signed with a THROWAWAY key" \
      "No release keystore (ANDROID_KEYSTORE_*, QT_ANDROID_KEYSTORE_*, or PLAY_UPLOAD_KEYSTORE_*) was provided. The APK installs, but it cannot update a Brulion APK signed with another key (uninstall first, which deletes app-private data) and later builds cannot update it. See scripts/android-new-keystore.sh."
  fi

  python3 scripts/tauri-android-signing.py patch --gradle "$GEN/app/build.gradle.kts"
}

run_package() {
  resolve_android_home
  [[ -f $GEN/app/build.gradle.kts ]] || die "$GEN/app/build.gradle.kts not found"
  [[ -f $GEN/tauri.settings.gradle ]] || die "$GEN/tauri.settings.gradle not found (Rust build.rs codegen missing)"

  info "Brulion $VERSION for Android / Tauri v2 — package (SDK $ANDROID_HOME)"

  python3 "$HELPERS" restore-local-plugins --gen-dir "$GEN" --repo-root "$ROOT"
  stage_jnilibs
  configure_signing
  # Each ABI flavor takes its versionCode from tauri.properties (written by the prepare stage).
  python3 "$HELPERS" patch-version-codes --gradle "$GEN/app/build.gradle.kts"

  # Apply Play / Beside manifest overlays into AGP's real `src/release/AndroidManifest.xml` sourceSet.
  rm -f "$GEN/app/src/main/AndroidManifest.beside.xml"
  if [[ ${BRULION_ANDROID_PLAY:-0} == 1 && -f android/play/AndroidManifest.xml ]]; then
    info "Applying Google Play manifest overlay (android/play/AndroidManifest.xml)"
    mkdir -p "$GEN/app/src/release"
    cp android/play/AndroidManifest.xml "$GEN/app/src/release/AndroidManifest.xml"
  else
    rm -f "$GEN/app/src/release/AndroidManifest.xml"
  fi

  if [[ -n ${BRULION_ANDROID_ID_SUFFIX:-} && -f android/beside/AndroidManifest.xml ]]; then
    info "Applying side-by-side manifest overlay (BRULION_ANDROID_ID_SUFFIX=$BRULION_ANDROID_ID_SUFFIX)"
    python3 - "$GEN/app/build.gradle.kts" "$BRULION_ANDROID_ID_SUFFIX" "${BRULION_ANDROID_LABEL:-Brulion Dev}" <<'PY'
import re, sys
from pathlib import Path
gradle_path, suffix, label = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
src = gradle_path.read_text(encoding="utf-8")
if "applicationIdSuffix" not in src:
    src = re.sub(
        r'(defaultConfig\s*\{)',
        rf'\1\n        applicationIdSuffix = "{suffix}"\n        manifestPlaceholders["brulionLabel"] = "{label}"',
        src,
        count=1,
    )
    gradle_path.write_text(src, encoding="utf-8")
PY
    mkdir -p "$GEN/app/src/release"
    if [[ -f $GEN/app/src/release/AndroidManifest.xml ]]; then
      python3 - "$GEN/app/src/release/AndroidManifest.xml" android/beside/AndroidManifest.xml <<'PY'
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ANDROID_NS = "http://schemas.android.com/apk/res/android"
TOOLS_NS = "http://schemas.android.com/tools"
ET.register_namespace("android", ANDROID_NS)
ET.register_namespace("tools", TOOLS_NS)

base_path, overlay_path = Path(sys.argv[1]), Path(sys.argv[2])
base_tree = ET.parse(base_path)
base_root = base_tree.getroot()
overlay_root = ET.parse(overlay_path).getroot()

TOOLS_LIST_ATTRS = {
    f"{{{TOOLS_NS}}}replace",
    f"{{{TOOLS_NS}}}remove",
    f"{{{TOOLS_NS}}}ignore",
}

def merge_attrs(dst, src):
    for key, val in src.attrib.items():
        if key in TOOLS_LIST_ATTRS and key in dst.attrib:
            parts = [p.strip() for p in dst.attrib[key].split(",") if p.strip()]
            for item in (p.strip() for p in val.split(",") if p.strip()):
                if item not in parts:
                    parts.append(item)
            dst.attrib[key] = ",".join(parts)
        else:
            dst.attrib[key] = val

for child in overlay_root:
    if child.tag == "application":
        base_app = base_root.find("application")
        if base_app is None:
            base_root.append(child)
        else:
            merge_attrs(base_app, child)
            for grand in child:
                base_app.append(grand)
    else:
        base_root.append(child)

base_tree.write(base_path, encoding="utf-8", xml_declaration=True)
PY
    else
      cp android/beside/AndroidManifest.xml "$GEN/app/src/release/AndroidManifest.xml"
    fi
  fi

  # Remove any legacy `org.gradle.workers.max=1` throttle left in an existing local gen/android:
  # Rust libraries are prebuilt before Gradle runs, so the tauri-api copy race cannot occur.
  if [[ -f $GEN/gradle.properties ]] && grep -q 'tauri-api copy race' "$GEN/gradle.properties"; then
    python3 - "$GEN/gradle.properties" <<'PY'
import sys
from pathlib import Path
p = Path(sys.argv[1])
lines = p.read_text(encoding="utf-8").splitlines()
out = [
    line for line in lines
    if "tauri-api copy race" not in line and line.strip() != "org.gradle.workers.max=1"
]
p.write_text("\n".join(out).rstrip() + "\n", encoding="utf-8")
PY
  fi

  chmod +x "$GEN/gradlew"
  rm -rf "$GEN/app/build/outputs" # never pick up an APK/AAB from an earlier run
  mkdir -p "$OUT_DIR"

  local gradle_common=(--warn)
  if [[ ${BRULION_ANDROID_GRADLE_NO_DAEMON:-0} == 1 ]]; then
    gradle_common+=(--no-daemon)
  fi

  local final_aab=""
  if [[ $build_aab == 1 ]]; then
    local aab_abis=() aab_archs=() aab_excludes=(-x rustBuildUniversalRelease) t
    for t in "${aab_targets[@]}"; do
      aab_abis+=("$(target_abi "$t")")
      aab_archs+=("$(target_arch "$t")")
      aab_excludes+=(-x "rustBuild$(target_gradle_arch "$t")Release")
    done
    local abi_csv arch_csv target_csv
    abi_csv=$(join_by , "${aab_abis[@]}")
    arch_csv=$(join_by , "${aab_archs[@]}")
    target_csv=$(join_by , "${aab_targets[@]}")

    info "Gradle bundleUniversalRelease (ABIs: $abi_csv)"
    (
      cd "$GEN"
      ./gradlew bundleUniversalRelease \
        "-PabiList=$abi_csv" \
        "-ParchList=$arch_csv" \
        "-PtargetList=$target_csv" \
        -PbrulionCompressJniLibs=false \
        "${aab_excludes[@]}" \
        "${gradle_common[@]}"
    )

    local universal_aab=$GEN/app/build/outputs/bundle/universalRelease/app-universal-release.aab
    local aab=""
    if [[ -f $universal_aab ]]; then
      aab=$universal_aab
    else
      local release_aabs=()
      mapfile -t release_aabs < <(
        find "$GEN/app/build/outputs/bundle" -type f -name '*.aab' -path '*elease*' ! -name '*-unsigned.aab' 2>/dev/null | sort
      )
      if ((${#release_aabs[@]} == 1)); then
        aab=${release_aabs[0]}
      elif ((${#release_aabs[@]} > 1)); then
        die "expected a single release AAB under $GEN/app/build/outputs/bundle, found ${#release_aabs[@]}: ${release_aabs[*]}"
      else
        die "AAB not found under $GEN/app/build/outputs/bundle"
      fi
    fi

    python3 "$HELPERS" verify-package \
      --kind aab \
      --path "$aab" \
      --lib-name "$LIB_NAME" \
      --expected-abis "$abi_csv" \
      --webview-debugging "$webview_debugging"

    final_aab=$OUT_DIR/brulion-$VERSION-tauri.aab
    cp "$aab" "$final_aab"
  fi

  if [[ $split_abi == 1 ]]; then
    local apk_tasks=() apk_excludes=() t
    for t in "${apk_targets[@]}"; do
      apk_tasks+=("assemble$(target_gradle_arch "$t")Release")
      apk_excludes+=(-x "rustBuild$(target_gradle_arch "$t")Release")
    done
    info "Gradle ${apk_tasks[*]} (compressed .so APKs)"
    (
      cd "$GEN"
      ./gradlew "${apk_tasks[@]}" \
        -PbrulionCompressJniLibs=true \
        "${apk_excludes[@]}" \
        "${gradle_common[@]}"
    )
  else
    local apk_abis=() apk_archs=() apk_excludes=(-x rustBuildUniversalRelease) t
    for t in "${apk_targets[@]}"; do
      apk_abis+=("$(target_abi "$t")")
      apk_archs+=("$(target_arch "$t")")
      apk_excludes+=(-x "rustBuild$(target_gradle_arch "$t")Release")
    done
    local abi_csv arch_csv target_csv
    abi_csv=$(join_by , "${apk_abis[@]}")
    arch_csv=$(join_by , "${apk_archs[@]}")
    target_csv=$(join_by , "${apk_targets[@]}")
    info "Gradle assembleUniversalRelease (ABIs: $abi_csv, compressed .so APK)"
    (
      cd "$GEN"
      ./gradlew assembleUniversalRelease \
        "-PabiList=$abi_csv" \
        "-ParchList=$arch_csv" \
        "-PtargetList=$target_csv" \
        -PbrulionCompressJniLibs=true \
        "${apk_excludes[@]}" \
        "${gradle_common[@]}"
    )
  fi

  # --- collect & verify outputs --------------------------------------------------------------

  info "Build outputs"
  find "$GEN/app/build/outputs" -type f \( -name '*.apk' -o -name '*.aab' \) -print | sort

  local release_apks=()
  mapfile -t release_apks < <(
    find "$GEN/app/build/outputs/apk" -type f -name '*release.apk' ! -name '*-unsigned.apk' 2>/dev/null | sort
  )
  if ((${#release_apks[@]} == 0)); then
    if find "$GEN/app/build/outputs/apk" -type f -name '*-unsigned.apk' 2>/dev/null | grep -q .; then
      die "Gradle produced only unsigned APK(s): the release signing config was not applied"
    fi
    die "no signed release APK found under $GEN/app/build/outputs/apk"
  fi

  local apksigner
  apksigner=$(find "$ANDROID_HOME/build-tools" -mindepth 2 -maxdepth 2 -name apksigner 2>/dev/null |
    sort -V | tail -n 1 || true)
  if [[ -z $apksigner ]]; then
    warn "apksigner not found" "Skipping the APK signature check (no build-tools in $ANDROID_HOME)"
  fi

  rm -f "$OUT_DIR"/brulion-"$VERSION"-*.apk
  local final_apks=() final_codes=() primary_apk="" apk certs abi_tag dest code_abi expected_code actual_code
  for apk in "${release_apks[@]}"; do
    if [[ -n $apksigner ]]; then
      info "Verifying the APK signature ($apk)"
      # Via bash: the wrapper script's #!/bin/bash does not exist everywhere (NixOS).
      certs=$(bash "$apksigner" verify --print-certs "$apk") || die "apksigner could not verify $apk"
      grep -E 'Signer #1 certificate (DN|SHA-256)|V[0-9]+ Signer: certificate (DN|SHA-256)' <<<"$certs" || printf '%s\n' "$certs"
    fi

    abi_tag=$(python3 "$HELPERS" verify-package \
      --kind apk \
      --path "$apk" \
      --lib-name "$LIB_NAME" \
      --expect-compressed \
      --webview-debugging "$webview_debugging" \
      --print-abi-tag) || die "APK verification failed for $apk"

    if [[ $split_abi == 1 && $abi_tag == "tauri" ]]; then
      die "BRULION_ANDROID_SPLIT_ABI=1 expected single-ABI APKs, but $apk contains multiple ABIs"
    fi

    # The APK's versionCode is its ABI's (the multi-ABI APK's: the universal one), as the helper
    # derives it from the same config; an Android project prepared before the ABI flavors had
    # codes of their own gives every APK the universal one.
    code_abi=universal
    [[ $split_abi != 1 ]] || code_abi=$abi_tag
    expected_code=$(python3 "$HELPERS" version-code --abi "$code_abi" \
      ${config_overlay_args[@]+"${config_overlay_args[@]}"}) || die "no versionCode for the ABI $code_abi"
    actual_code=$(python3 "$HELPERS" apk-version-code "$apk") || die "cannot read the versionCode of $apk"
    [[ $actual_code == "$expected_code" ]] ||
      die "$apk has versionCode $actual_code, expected $expected_code ($code_abi): run the prepare stage again (it writes the per-ABI codes into $GEN/app/tauri.properties)"

    dest=$OUT_DIR/brulion-$VERSION-$abi_tag$apk_suffix.apk
    if [[ -e $dest ]]; then
      die "duplicate APK output $dest (from $apk)"
    fi
    cp "$apk" "$dest"
    final_apks+=("$dest")
    final_codes+=("$actual_code")
    if [[ $abi_tag == "arm64-v8a" || -z $primary_apk ]]; then
      primary_apk=$dest
    fi
  done

  if [[ $split_abi == 1 && ${#final_apks[@]} != ${#apk_targets[@]} ]]; then
    die "expected ${#apk_targets[@]} split APK(s) for (${apk_targets[*]}), produced ${#final_apks[@]}: ${final_apks[*]}"
  fi

  if [[ -n ${GITHUB_OUTPUT:-} ]]; then
    {
      echo "version=$VERSION"
      echo "apk=$primary_apk"
      echo "apks=${final_apks[*]}"
      echo "aab=$final_aab"
      echo "signing=$SIGNING"
    } >>"$GITHUB_OUTPUT"
  fi

  info "Done"
  local sum_files=() f
  for f in "${final_apks[@]}"; do
    sum_files+=("$(basename -- "$f")")
  done
  [[ -n $final_aab ]] && sum_files+=("$(basename -- "$final_aab")")
  (cd "$OUT_DIR" && sha256sum -- "${sum_files[@]}")
  local i
  for i in "${!final_apks[@]}"; do
    echo "APK: $ROOT/${final_apks[$i]} (versionCode ${final_codes[$i]})"
  done
  [[ -z $final_aab ]] || echo "AAB: $ROOT/$final_aab"
}

case $STAGE in
  all)
    run_prepare
    run_rust
    run_package
    ;;
  prepare)
    run_prepare
    ;;
  rust)
    run_rust
    ;;
  package)
    run_package
    ;;
esac
