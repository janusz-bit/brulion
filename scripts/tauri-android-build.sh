#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Build a signed Brulion Tauri v2 Android APK (optionally also an AAB) with the Tauri CLI.
# Idempotent: safe to run again; the generated Android project (src-tauri/gen/android, not
# committed) is created on first use and patched in place.
#
# Usage: scripts/tauri-android-build.sh [extra `tauri android build` arguments, e.g. --config FILE]
#
# Requirements: Node + npm, Python 3, Rust with the Android targets, JDK 17+, Android SDK and NDK.
#
# Environment:
#   ANDROID_HOME (or ANDROID_SDK_ROOT)      Android SDK (required)
#   NDK_HOME (or ANDROID_NDK_HOME)          Android NDK (default: newest $ANDROID_HOME/ndk/*)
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
#
# Output: dist-android-tauri/brulion-<version>-<abi>.apk (or -tauri.apk when SPLIT_ABI=0)
# (+ brulion-<version>-tauri.aab when BRULION_ANDROID_AAB=1). On GitHub Actions the paths
# and metadata are also written to $GITHUB_OUTPUT as `version`, `apk`, `apks`, `aab` and `signing`.
set -euo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

GEN=src-tauri/gen/android
OUT_DIR=dist-android-tauri
KS_PROPS=$GEN/keystore.properties
THROWAWAY_KS=$GEN/brulion-throwaway.jks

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

case ${1:-} in -h | --help)
  awk 'NR > 2 && /^#/ { sub(/^# ?/, ""); print; next } NR > 2 { exit }' "${BASH_SOURCE[0]}"
  exit 0
  ;;
esac

# --- prerequisites ---------------------------------------------------------------------------

command -v node >/dev/null || die "node is not installed"
command -v npm >/dev/null || die "npm is not installed"
command -v python3 >/dev/null || die "python3 is not installed"

export ANDROID_HOME=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
[[ -n $ANDROID_HOME && -d $ANDROID_HOME ]] || die "set ANDROID_HOME to the Android SDK directory"

if [[ -z ${NDK_HOME:-} ]]; then
  if [[ -n ${ANDROID_NDK_HOME:-} ]]; then
    NDK_HOME=$ANDROID_NDK_HOME
  else
    NDK_HOME=$(find "$ANDROID_HOME/ndk" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | sort -V | tail -n 1 || true)
  fi
fi
[[ -n ${NDK_HOME:-} && -f $NDK_HOME/source.properties ]] ||
  die "Android NDK not found: install one (sdkmanager \"ndk;27.2.12479018\") and set NDK_HOME"
export NDK_HOME

KEYTOOL=$(command -v keytool || true)
if [[ -z $KEYTOOL && -n ${JAVA_HOME:-} && -x $JAVA_HOME/bin/keytool ]]; then
  KEYTOOL=$JAVA_HOME/bin/keytool
fi

VERSION=$(python3 -c "import json; print(json.load(open('src-tauri/tauri.conf.json'))['version'])")
[[ -n $VERSION ]] || die "could not read version from src-tauri/tauri.conf.json"

split_abi=${BRULION_ANDROID_SPLIT_ABI:-1}
build_aab=${BRULION_ANDROID_AAB:-0}

validate_target() {
  case $1 in
    aarch64) echo aarch64-linux-android ;;
    armv7) echo armv7-linux-androideabi ;;
    i686) echo i686-linux-android ;;
    x86_64) echo x86_64-linux-android ;;
    *) die "unknown Android target '$1' (expected: aarch64, armv7, i686, x86_64)" ;;
  esac
}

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

rust_targets=()
add_rust_target() {
  local rt
  rt=$(validate_target "$1")
  local existing
  for existing in "${rust_targets[@]}"; do
    [[ $existing == "$rt" ]] && return 0
  done
  rust_targets+=("$rt")
}

for target in "${apk_targets[@]}"; do
  add_rust_target "$target"
done
if [[ $build_aab == 1 ]]; then
  for target in "${aab_targets[@]}"; do
    add_rust_target "$target"
  done
fi

# Enable LLD safe Identical Code Folding on Android targets to fold identical monomorphized Rust
# functions without changing function-pointer semantics.
for rt in "${rust_targets[@]}"; do
  env_key="CARGO_TARGET_${rt^^}_RUSTFLAGS"
  env_key=${env_key//-/_}
  current_flags=${!env_key:-}
  if [[ $current_flags != *"--icf="* ]]; then
    export "$env_key=${current_flags:+$current_flags }-C link-arg=-Wl,--icf=safe"
  fi
done

# Pin the Rust toolchain to src-tauri/rust-toolchain.toml even for commands invoked from repo root.
if command -v rustup >/dev/null; then
  if [[ -z ${RUSTUP_TOOLCHAIN:-} && -f src-tauri/rust-toolchain.toml ]]; then
    toolchain_channel=$(sed -nE 's/^channel *= *"([^"]+)".*/\1/p' src-tauri/rust-toolchain.toml | head -n 1)
    if [[ -n $toolchain_channel ]]; then
      export RUSTUP_TOOLCHAIN=$toolchain_channel
    fi
  fi
  installed_targets=$(cd src-tauri && rustup target list --installed)
  missing_targets=()
  for rt in "${rust_targets[@]}"; do
    if ! grep -qx "$rt" <<<"$installed_targets"; then
      missing_targets+=("$rt")
    fi
  done
  if ((${#missing_targets[@]} > 0)); then
    info "Installing missing Rust Android targets: ${missing_targets[*]}"
    (cd src-tauri && rustup target add "${missing_targets[@]}")
  fi
fi

info "Brulion $VERSION for Android / Tauri v2 (SDK $ANDROID_HOME, NDK $NDK_HOME)"

# --- 0. web frontend & Tauri CLI -------------------------------------------------------------

if [[ ! -d web/node_modules ]]; then
  info "Installing web dependencies (web/node_modules)"
  npm --prefix web ci
fi
info "Building web frontend (web/dist, TAURI_ENV_PLATFORM=android)"
TAURI_ENV_PLATFORM=android npm --prefix web run build
[[ -f web/dist/index.html ]] || die "web build did not produce web/dist/index.html"

TAURI_BIN=""
if [[ -x $ROOT/web/node_modules/.bin/tauri ]]; then
  TAURI_BIN=$ROOT/web/node_modules/.bin/tauri
else
  command -v npx >/dev/null || die "npx is not installed (and web/node_modules/.bin/tauri not found)"
  info "Resolving Tauri v2 CLI via npx (@tauri-apps/cli@2)"
  resolved_tauri=$(npx --yes --package=@tauri-apps/cli@2 -- sh -c 'command -v tauri' | tail -n 1 || true)
  if [[ -n $resolved_tauri && -x $resolved_tauri ]]; then
    TAURI_BIN=$resolved_tauri
  fi
fi

if [[ -n $TAURI_BIN ]]; then
  # Clear npm_execpath/package-manager env vars so `tauri android init` records the direct
  # Node entry script rather than `npm run -- tauri` (there is no root package.json).
  TAURI_CMD=(env -u npm_execpath -u npm_config_user_agent -u PNPM_PACKAGE_NAME "$TAURI_BIN")
  info "Using Tauri CLI: $TAURI_BIN"
else
  TAURI_CMD=(npx --yes @tauri-apps/cli@2)
  info "Using Tauri CLI: npx --yes @tauri-apps/cli@2"
fi
tauri() { "${TAURI_CMD[@]}" "$@"; }

# --- 1. generated Android project ------------------------------------------------------------

if [[ ! -f $GEN/app/build.gradle.kts ]]; then
  info "Generating the Android project ($GEN)"
  # Targets were already verified/installed above (or come from Nix); skip rustup target add
  # inside `tauri android init` so scoped builds (e.g. aarch64 on PRs) stay lean.
  tauri android init --ci --skip-targets-install
else
  info "Reusing the existing Android project ($GEN)"
fi
[[ -f $GEN/app/build.gradle.kts ]] || die "tauri android init did not create $GEN/app/build.gradle.kts"

# When there is no root package.json (frontend lives under web/), ensure Gradle's generated
# BuildTask.kt invokes Node + the resolved Tauri CLI script directly rather than `npm run -- tauri`
# or bare `node tauri` (older @tauri-apps/cli < 2.13 without node_script_command).
build_task_kt=$GEN/buildSrc/src/main/kotlin/BuildTask.kt
if [[ -f $build_task_kt && -n $TAURI_BIN && ! -f $ROOT/package.json ]]; then
  node_bin=$(command -v node)
  python3 - "$build_task_kt" "$node_bin" "$TAURI_BIN" <<'PY'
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
    updated = src
    updated = exec_re.sub(lambda _: new_exec, updated, count=1)
    updated = args_re.sub(lambda _: new_args, updated, count=1)
    if updated != src:
        path.write_text(updated, encoding="utf-8")
        print(f"{path}: configured BuildTask.kt to invoke {node_bin} {tauri_bin}")
PY
fi

# The build scripts of Tauri plugins (tauri-plugin 2.7) copy the whole tauri-android library,
# including the build/ outputs Gradle writes into it, into each plugin. With the configuration
# cache Gradle runs tasks in parallel, so the Rust build (and those copies) can overlap the
# Kotlin compilation of that library and fail with "failed to copy tauri-api to the plugin
# project ... No such file or directory". One Gradle worker keeps the two apart; the Rust
# build itself still uses every core.
gradle_props=$GEN/gradle.properties
if ! grep -q '^org\.gradle\.workers\.max=' "$gradle_props" 2>/dev/null; then
  printf '\n# brulion (scripts/tauri-android-build.sh): no parallel tasks, see the tauri-api copy race there\norg.gradle.workers.max=1\n' >>"$gradle_props"
fi

# Missing SDK platforms and build-tools are downloaded by Gradle (Android Gradle Plugin) itself;
# that needs a writable SDK with accepted licences (`sdkmanager --licenses`).

# --- 2. launcher icons -----------------------------------------------------------------------

[[ -f assets/logo-1024.png ]] || die "assets/logo-1024.png not found"
info "Generating launcher icons from assets/logo-1024.png"
work=$(mktemp -d)
# Same adaptive-icon background as the committed src-tauri/icons/android set.
icon_bg=$(sed -n 's:.*<color name="ic_launcher_background">\(#[0-9A-Fa-f]*\)</color>.*:\1:p' \
  src-tauri/icons/android/values/ic_launcher_background.xml 2>/dev/null || true)
# `-o` into a temp dir: `tauri icon` would otherwise also rewrite the committed desktop icons.
tauri icon assets/logo-1024.png --ios-color "${icon_bg:-#283045}" -o "$work/icons" >/dev/null
[[ -d $work/icons/android ]] || die "tauri icon did not produce Android icons"
cp -R "$work/icons/android/." "$GEN/app/src/main/res/"

# --- 3. release signing ----------------------------------------------------------------------

write_properties() { # <keystore> <alias> <store_pass> <key_pass>
  ANDROID_KEYSTORE_PASSWORD=$3 ANDROID_KEY_PASSWORD=$4 \
    python3 scripts/tauri-android-signing.py properties --out "$KS_PROPS" --store-file "$1" --key-alias "$2"
}

info "Configuring release signing"
signing=release
ks_source=""
ks_base64=""
ks_file=""
ks_store_pass=""
ks_key_pass=""
ks_alias=""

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
  if [[ -n $KEYTOOL ]]; then # fail early (and readably) on a wrong password or alias
    if ! out=$(ANDROID_KEYSTORE_PASSWORD=$ks_store_pass "$KEYTOOL" -list -keystore "$keystore" \
      -storepass:env ANDROID_KEYSTORE_PASSWORD -alias "$ks_alias" 2>&1); then
      printf '%s\n' "$out" >&2
      die "cannot open key '$ks_alias' in the release keystore from $ks_source (wrong password or alias?)"
    fi
  fi
  write_properties "$keystore" "$ks_alias" "$ks_store_pass" "$ks_key_pass"
elif [[ -f $KS_PROPS ]]; then
  echo "Using the existing $KS_PROPS"
  if grep -q 'brulion-throwaway' "$KS_PROPS"; then signing=throwaway; fi
else
  [[ -n $KEYTOOL ]] || die "keytool (from a JDK) is needed to create a signing key"
  info "No release keystore given: generating a throwaway signing key"
  rm -f "$THROWAWAY_KS"
  throwaway_pass=$(od -An -tx1 -N24 /dev/urandom | tr -d ' \n')
  ANDROID_KEYSTORE_PASSWORD=$throwaway_pass "$KEYTOOL" -genkeypair -noprompt \
    -keystore "$THROWAWAY_KS" -storetype PKCS12 \
    -storepass:env ANDROID_KEYSTORE_PASSWORD -keypass:env ANDROID_KEYSTORE_PASSWORD \
    -alias brulion-throwaway -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Brulion unofficial build, O=Throwaway key" >/dev/null 2>&1 ||
    die "keytool could not create $THROWAWAY_KS"
  write_properties "$ROOT/$THROWAWAY_KS" brulion-throwaway "$throwaway_pass" ""
  unset throwaway_pass
  signing=throwaway
fi

# Clear raw secret env vars now that keystore.properties (mode 600) has been written.
unset ks_base64 ks_store_pass ks_key_pass \
  ANDROID_KEYSTORE_BASE64 ANDROID_KEYSTORE_PASSWORD ANDROID_KEY_PASSWORD \
  QT_ANDROID_KEYSTORE_BASE64 QT_ANDROID_KEYSTORE_STORE_PASS QT_ANDROID_KEYSTORE_KEY_PASS \
  PLAY_UPLOAD_KEYSTORE_BASE64 PLAY_UPLOAD_KEYSTORE_STORE_PASS PLAY_UPLOAD_KEYSTORE_KEY_PASS

if [[ $signing == throwaway ]]; then
  warn "APK signed with a THROWAWAY key" \
    "No release keystore (ANDROID_KEYSTORE_*, QT_ANDROID_KEYSTORE_*, or PLAY_UPLOAD_KEYSTORE_*) was provided. The APK installs, but it cannot update a Brulion APK signed with another key (uninstall first, which deletes app-private data) and later builds cannot update it. See scripts/android-new-keystore.sh."
fi

python3 scripts/tauri-android-signing.py patch --gradle "$GEN/app/build.gradle.kts"

# --- 3b. Play / Beside manifest overlays -----------------------------------------------------
# Apply `android/play/AndroidManifest.xml` (strips MANAGE_EXTERNAL_STORAGE & USE_EXACT_ALARM
# for Google Play Store SAF compliance) when BRULION_ANDROID_PLAY=1, and
# `android/beside/AndroidManifest.xml` when BRULION_ANDROID_ID_SUFFIX is set.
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
  mkdir -p "$GEN/app/src/main"
  cp android/beside/AndroidManifest.xml "$GEN/app/src/main/AndroidManifest.beside.xml"
fi

# --- 4. build --------------------------------------------------------------------------------
#
# Run AAB and APK builds as separate Gradle invocations (sharing compiled Rust targets in
# src-tauri/target/) so our build.gradle.kts packaging patch keeps AAB .so libraries uncompressed
# and page-aligned for Google Play while DEFLATE-compressing .so libraries inside sideloaded APKs.

rm -rf "$GEN/app/build/outputs" # never pick up an APK/AAB from an earlier run
mkdir -p "$OUT_DIR"

final_aab=""
if [[ $build_aab == 1 ]]; then
  aab_args=(android build --ci --aab --config '{"build":{"beforeBuildCommand":""}}')
  for target in "${aab_targets[@]}"; do
    aab_args+=(--target "$target")
  done
  aab_args+=("$@")
  info "tauri ${aab_args[*]}"
  tauri "${aab_args[@]}"

  universal_aab=$GEN/app/build/outputs/bundle/universalRelease/app-universal-release.aab
  aab=""
  if [[ -f $universal_aab ]]; then
    aab=$universal_aab
  else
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
  final_aab=$OUT_DIR/brulion-$VERSION-tauri.aab
  cp "$aab" "$final_aab"
fi

apk_args=(android build --ci --apk --config '{"build":{"beforeBuildCommand":""}}')
if [[ $split_abi == 1 ]]; then
  apk_args+=(--split-per-abi)
fi
for target in "${apk_targets[@]}"; do
  apk_args+=(--target "$target")
done
apk_args+=("$@")
info "tauri ${apk_args[*]}"
tauri "${apk_args[@]}"

# --- 5. collect the outputs ------------------------------------------------------------------

info "Build outputs"
find "$GEN/app/build/outputs" -type f \( -name '*.apk' -o -name '*.aab' \) -print | sort

mapfile -t release_apks < <(
  find "$GEN/app/build/outputs/apk" -type f -name '*release.apk' ! -name '*-unsigned.apk' 2>/dev/null | sort
)
if ((${#release_apks[@]} == 0)); then
  if find "$GEN/app/build/outputs/apk" -type f -name '*-unsigned.apk' 2>/dev/null | grep -q .; then
    die "Gradle produced only unsigned APK(s): the release signing config was not applied"
  fi
  die "no signed release APK found under $GEN/app/build/outputs/apk"
fi

apksigner=$(find "$ANDROID_HOME/build-tools" -mindepth 2 -maxdepth 2 -name apksigner 2>/dev/null |
  sort -V | tail -n 1 || true)
if [[ -z $apksigner ]]; then
  warn "apksigner not found" "Skipping the APK signature check (no build-tools in $ANDROID_HOME)"
fi

rm -f "$OUT_DIR"/brulion-"$VERSION"-*.apk
final_apks=()
primary_apk=""

for apk in "${release_apks[@]}"; do
  if [[ -n $apksigner ]]; then
    info "Verifying the APK signature ($apk)"
    # Via bash: the wrapper script's #!/bin/bash does not exist everywhere (NixOS).
    certs=$(bash "$apksigner" verify --print-certs "$apk") || die "apksigner could not verify $apk"
    grep -E 'Signer #1 certificate (DN|SHA-256)' <<<"$certs" || printf '%s\n' "$certs"
  fi

  abi_tag=$(python3 - "$apk" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as zf:
    abis = sorted({
        name.split("/")[1]
        for name in zf.namelist()
        if name.startswith("lib/") and name.endswith(".so") and len(name.split("/")) >= 3
    })
if len(abis) == 1:
    print(abis[0])
elif len(abis) > 1:
    print("tauri")
else:
    sys.exit("APK contains no native libraries under lib/")
PY
  ) || die "could not inspect ABIs in $apk"

  if [[ $split_abi == 1 && $abi_tag == "tauri" ]]; then
    die "BRULION_ANDROID_SPLIT_ABI=1 expected single-ABI APKs, but $apk contains multiple ABIs"
  fi

  dest=$OUT_DIR/brulion-$VERSION-$abi_tag.apk
  if [[ -e $dest ]]; then
    die "duplicate APK output $dest (from $apk)"
  fi
  cp "$apk" "$dest"
  final_apks+=("$dest")
  if [[ $abi_tag == "arm64-v8a" || -z $primary_apk ]]; then
    primary_apk=$dest
  fi
done

if [[ -n ${GITHUB_OUTPUT:-} ]]; then
  {
    echo "version=$VERSION"
    echo "apk=$primary_apk"
    echo "apks=${final_apks[*]}"
    echo "aab=$final_aab"
    echo "signing=$signing"
  } >>"$GITHUB_OUTPUT"
fi

info "Done"
sum_files=()
for f in "${final_apks[@]}"; do
  sum_files+=("$(basename -- "$f")")
done
[[ -n $final_aab ]] && sum_files+=("$(basename -- "$final_aab")")
(cd "$OUT_DIR" && sha256sum -- "${sum_files[@]}")
for f in "${final_apks[@]}"; do
  echo "APK: $ROOT/$f"
done
[[ -z $final_aab ]] || echo "AAB: $ROOT/$final_aab"
