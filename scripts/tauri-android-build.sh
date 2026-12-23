#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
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
#   BRULION_ANDROID_PLAY=1                  Google Play flavor: applies android/play/AndroidManifest.xml,
#                                           defaults BRULION_ANDROID_ID_SUFFIX=.play
#                                           (io.github.januszbit.brulion.play) and BRULION_ANDROID_LABEL=Brulion,
#                                           prefers PLAY_UPLOAD_KEYSTORE_*, and verifies built APKs/AABs have
#                                           the .play package ID and no Play-restricted permissions;
#                                           always exports BRULION_UPDATE_CHECK=0 (no GitHub update check)
#     PLAY_UPLOAD_KEYSTORE_BASE64 (or _PATH/_FILE), PLAY_UPLOAD_KEYSTORE_STORE_PASS,
#     PLAY_UPLOAD_KEYSTORE_KEY_PASS (default: store pass), PLAY_UPLOAD_KEYSTORE_ALIAS
#   BRULION_ANDROID_ID_SUFFIX               optional Android applicationIdSuffix (e.g. .dev for side-by-side
#                                           install; defaults to .play when BRULION_ANDROID_PLAY=1; replaced
#                                           or removed cleanly on every run)
#   BRULION_ANDROID_LABEL                   optional Android launcher label override (defaults to Brulion
#                                           when BRULION_ANDROID_PLAY=1, Brulion Dev when a non-Play
#                                           BRULION_ANDROID_ID_SUFFIX is set)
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
# and metadata are also written to $GITHUB_OUTPUT as `version`, `apk`, `apks`, `aab`, `signing`, and `package_id`.
#
# versionCode: every ABI's APK has its own, (major*1000000 + minor*1000 + patch) * 10 + the ABI's
# digit (1 armeabi-v7a, 2 arm64-v8a, 3 x86, 4 x86_64; 0 the multi-ABI -tauri.apk and the .aab), so
# the APKs of one release can stand side by side in an F-Droid repository (scripts/fdroid-repo.sh)
# and each updates any earlier release. scripts/tauri-android-helpers.py derives the codes
# (write-metadata, in the prepare stage) and gives them to the Gradle project's ABI flavors
# (patch-version-codes); the package stage checks each APK's manifest against them.
set -euo pipefail

work=""
cleanup() {
  if [[ -n $work && -d $work ]]; then
    rm -rf "$work"
  fi
}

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

# --- flavor, Gradle suffix/label & manifest verification helpers -----------------------------

resolve_flavor_config() {
  local play=${BRULION_ANDROID_PLAY:-0}
  case $play in
    0 | 1) ;;
    *) die "BRULION_ANDROID_PLAY must be 0 or 1, not '$play'" ;;
  esac

  local suffix=${BRULION_ANDROID_ID_SUFFIX:-}
  local label=${BRULION_ANDROID_LABEL:-}
  local default_product=${APP_PRODUCT_NAME:-Brulion}

  if [[ $play == 1 ]]; then
    if [[ -z $suffix ]]; then
      suffix=".play"
    elif [[ $suffix != ".play" ]]; then
      die "BRULION_ANDROID_PLAY=1 requires BRULION_ANDROID_ID_SUFFIX=.play (got '$suffix')"
    fi
    if [[ -z $label ]]; then
      label=$default_product
    fi
  elif [[ -n $suffix ]]; then
    if [[ ! $suffix =~ ^\.[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)*$ ]]; then
      die "invalid BRULION_ANDROID_ID_SUFFIX '$suffix' (expected dot-prefixed package suffix like .dev or .play)"
    fi
    if [[ -z $label ]]; then
      label="$default_product Dev"
    fi
  fi

  if [[ $label == *$'\n'* || $label == *$'\r'* ]]; then
    die "BRULION_ANDROID_LABEL must be a single line"
  fi

  # Google Play updates the app itself and the privacy policy says the Play app never asks GitHub
  # for a newer release: compile the Play library without the update check (read at compile time
  # by src-tauri/src/platform_desktop.rs). Other builds keep their own value (F-Droid sets 0).
  if [[ $play == 1 ]]; then
    case ${BRULION_UPDATE_CHECK:-0} in
      0 | [Ff][Aa][Ll][Ss][Ee] | [Oo][Ff][Ff] | [Nn][Oo]) ;;
      *)
        warn "BRULION_UPDATE_CHECK=$BRULION_UPDATE_CHECK ignored" \
          "BRULION_ANDROID_PLAY=1 builds never check GitHub for updates; using BRULION_UPDATE_CHECK=0"
        ;;
    esac
    export BRULION_UPDATE_CHECK=0
  fi

  PLAY_MODE=$play
  EFFECTIVE_ID_SUFFIX=$suffix
  EFFECTIVE_LABEL=$label
  EXPECTED_PACKAGE_ID="${APP_IDENTIFIER}${suffix}"
}

patch_gradle_flavor() {
  local gradle_path=$1
  local suffix=$2
  local label=$3
  python3 - "$gradle_path" "$suffix" "$label" <<'PY'
import os
import re
import sys
import tempfile
from pathlib import Path

MARK_BEGIN = "// >>> brulion-flavor"
MARK_END = "// <<< brulion-flavor"
SUFFIX_RE = re.compile(r"^\.[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)*$")
LEGACY_SUFFIX_LINE_RE = re.compile(r'^[ \t]*applicationIdSuffix[ \t]*=[ \t]*"(?:\\.|[^"\\])*"[ \t]*(?://.*)?$')
LEGACY_LABEL_LINE_RE = re.compile(
    r'^[ \t]*manifestPlaceholders\[[ \t]*"brulionLabel"[ \t]*\][ \t]*=[ \t]*"(?:\\.|[^"\\])*"[ \t]*(?://.*)?$'
)


def code_mask(src: str) -> list[bool]:
    n = len(src)
    code = [True] * n
    i = 0

    def blank(start: int, end: int) -> None:
        for k in range(start, min(end, n)):
            code[k] = False

    while i < n:
        if src.startswith("//", i):
            end = src.find("\n", i)
            end = n if end < 0 else end
            blank(i, end)
            i = end
        elif src.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if src.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif src.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            blank(i, j)
            i = j
        elif src.startswith('"""', i):
            end = src.find('"""', i + 3)
            end = n if end < 0 else end + 3
            while end < n and src[end] == '"':
                end += 1
            blank(i, end)
            i = end
        elif src[i] == '"':
            j = i + 1
            while j < n and src[j] not in '"\n':
                j += 2 if src[j] == "\\" else 1
            blank(i, j + 1)
            i = j + 1
        elif src[i] == "'":
            m = re.match(r"'(?:\\u[0-9a-fA-F]{4}|\\.|[^'\\\n])'", src[i : i + 8])
            if m:
                blank(i, i + m.end())
                i += m.end()
            else:
                i += 1
        else:
            i += 1
    return code


def matching_brace(src: str, code: list[bool], open_idx: int) -> int:
    depth = 0
    for k in range(open_idx, len(src)):
        if not code[k]:
            continue
        if src[k] == "{":
            depth += 1
        elif src[k] == "}":
            depth -= 1
            if depth == 0:
                return k
    raise ValueError(f"unbalanced braces starting at offset {open_idx}")


def find_block(pattern: str, src: str, code: list[bool], start: int = 0, end: int | None = None):
    end = len(src) if end is None else end
    for m in re.compile(pattern, re.M).finditer(src, start, end):
        text = m.group(0)
        first = m.start() + len(text) - len(text.lstrip())
        if text.strip() and code[first] and code[m.end() - 1]:
            open_idx = m.end() - 1
            return m, open_idx, matching_brace(src, code, open_idx)
    return None


def locate_default_config(text: str):
    code = code_mask(text)
    android = find_block(r"^[ \t]*android\s*\{", text, code)
    if android is None:
        raise ValueError("no top-level `android { ... }` block found")
    _, a_open, a_close = android
    dc = find_block(r"^[ \t]*defaultConfig\s*\{", text, code, a_open, a_close)
    if dc is None:
        raise ValueError("no `defaultConfig { ... }` block inside `android { ... }`")
    return dc, code


def kt_str(val: str) -> str:
    return '"' + val.replace("\\", "\\\\").replace('"', '\\"').replace("$", "\\$") + '"'


def atomic_write(path: Path, data: str) -> None:
    fd, tmp = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as fh:
            fh.write(data)
        mode = path.stat().st_mode & 0o7777 if path.exists() else 0o644
        os.chmod(tmp, mode)
        os.replace(tmp, path)
    except BaseException:
        if os.path.exists(tmp):
            os.unlink(tmp)
        raise


gradle_path, suffix, label = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
if suffix and not SUFFIX_RE.match(suffix):
    print(f"error: invalid applicationIdSuffix {suffix!r} (expected dot-prefixed package suffix like .dev or .play)", file=sys.stderr)
    sys.exit(1)
if any(ch in label for ch in ("\r", "\n", "\x00")):
    print("error: brulionLabel must be a single line without control characters", file=sys.stderr)
    sys.exit(1)
if not gradle_path.is_file():
    print(f"error: {gradle_path} not found", file=sys.stderr)
    sys.exit(1)

with open(gradle_path, encoding="utf-8", newline="") as fh:
    raw_src = fh.read()
eol = "\r\n" if "\r\n" in raw_src else "\n"
text = raw_src.replace("\r\n", "\n")

has_begin, has_end = MARK_BEGIN in text, MARK_END in text
if has_begin != has_end or text.count(MARK_BEGIN) > 1 or text.count(MARK_END) > 1:
    print(f"error: {gradle_path} has a broken brulion-flavor block (regenerate the Android project)", file=sys.stderr)
    sys.exit(1)

try:
    (dc_match, dc_open, dc_close), _ = locate_default_config(text)
except ValueError as err:
    print(f"error: {gradle_path}: {err}", file=sys.stderr)
    sys.exit(1)

# 1. Remove any existing managed brulion-flavor block.
if has_begin:
    b_idx = text.find(MARK_BEGIN)
    e_idx = text.find(MARK_END)
    if not (dc_open < b_idx < e_idx < dc_close):
        print(f"error: {gradle_path} has a broken brulion-flavor block outside defaultConfig", file=sys.stderr)
        sys.exit(1)
    b_line = text.rfind("\n", 0, b_idx) + 1
    e_nl = text.find("\n", e_idx)
    e_end = e_nl + 1 if e_nl >= 0 else len(text)
    text = text[:b_line] + text[e_end:]

# 2. Remove any legacy unmarked applicationIdSuffix / brulionLabel lines inside defaultConfig.
try:
    (dc_match, dc_open, dc_close), code = locate_default_config(text)
except ValueError as err:
    print(f"error: {gradle_path}: {err}", file=sys.stderr)
    sys.exit(1)

spans_to_remove: list[tuple[int, int]] = []
pos = text.find("\n", dc_open)
if pos >= 0:
    pos += 1
    while pos < dc_close:
        nl = text.find("\n", pos)
        line_end = nl if (nl >= 0 and nl < dc_close) else dc_close
        line_str = text[pos:line_end]
        stripped = line_str.lstrip(" \t")
        first_idx = pos + (len(line_str) - len(stripped))
        if stripped and first_idx < len(code) and code[first_idx]:
            if LEGACY_SUFFIX_LINE_RE.match(line_str) or LEGACY_LABEL_LINE_RE.match(line_str):
                rm_end = line_end + 1 if (nl >= 0 and nl < dc_close) else line_end
                spans_to_remove.append((pos, rm_end))
        if nl < 0 or nl >= dc_close:
            break
        pos = nl + 1

for start, end in reversed(spans_to_remove):
    text = text[:start] + text[end:]

# 3. Insert the fresh brulion-flavor block inside defaultConfig when suffix or label is set.
if suffix or label:
    try:
        (dc_match, dc_open, dc_close), _ = locate_default_config(text)
    except ValueError as err:
        print(f"error: {gradle_path}: {err}", file=sys.stderr)
        sys.exit(1)
    dc_line_start = text.rfind("\n", 0, dc_match.start()) + 1
    dc_indent = re.match(r"[ \t]*", text[dc_line_start:]).group(0)
    body_indent = dc_indent + "    "
    for line in text[dc_open + 1 : dc_close].splitlines():
        if line.strip():
            ind = re.match(r"[ \t]*", line).group(0)
            if ind.startswith(dc_indent) and len(ind) > len(dc_indent):
                body_indent = ind
            break
    block_lines = [f"{body_indent}{MARK_BEGIN}: managed by scripts/tauri-android-build.sh"]
    if suffix:
        block_lines.append(f"{body_indent}applicationIdSuffix = {kt_str(suffix)}")
    if label:
        block_lines.append(f'{body_indent}manifestPlaceholders["brulionLabel"] = {kt_str(label)}')
    block_lines.append(f"{body_indent}{MARK_END}")
    if text[dc_open + 1 : dc_open + 2] == "\n":
        text = text[: dc_open + 2] + "\n".join(block_lines) + "\n" + text[dc_open + 2 :]
    else:
        text = text[: dc_open + 1] + "\n" + "\n".join(block_lines) + "\n" + dc_indent + text[dc_open + 1 :]

out = text.replace("\n", eol)
if out != raw_src:
    atomic_write(gradle_path, out)
PY
}

apply_release_manifest_overlays() {
  local gen_dir=$1
  local play=$2
  local label=$3
  local play_manifest=${4:-android/play/AndroidManifest.xml}
  local beside_manifest=${5:-android/beside/AndroidManifest.xml}
  local release_manifest=$gen_dir/app/src/release/AndroidManifest.xml

  rm -f "$gen_dir/app/src/main/AndroidManifest.beside.xml" "$release_manifest"

  if [[ $play == 1 ]]; then
    [[ -f $play_manifest ]] || die "$play_manifest not found (required for BRULION_ANDROID_PLAY=1)"
    info "Applying Google Play manifest overlay ($play_manifest)"
    mkdir -p "$gen_dir/app/src/release"
    cp "$play_manifest" "$release_manifest"
  fi

  if [[ -n $label ]]; then
    [[ -f $beside_manifest ]] || die "$beside_manifest not found (required for launcher label override)"
    info "Applying launcher label manifest overlay ($beside_manifest, label=$label)"
    mkdir -p "$gen_dir/app/src/release"
    if [[ -f $release_manifest ]]; then
      python3 - "$release_manifest" "$beside_manifest" <<'PY'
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
      cp "$beside_manifest" "$release_manifest"
    fi
  fi
}

verify_package_manifest() {
  python3 - "$@" <<'PY'
import argparse
import struct
import sys
import zipfile
from dataclasses import dataclass, field
from pathlib import Path

ANDROID_NS = "http://schemas.android.com/apk/res/android"
AXML_FILE = 0x0003
AXML_STRING_POOL = 0x0001
AXML_RESOURCE_MAP = 0x0180
AXML_START_ELEMENT = 0x0102
AXML_END_ELEMENT = 0x0103
AXML_NONE = 0xFFFFFFFF
AXML_UTF8_FLAG = 0x0100
AXML_TYPE_REFERENCE = 0x01
AXML_TYPE_STRING = 0x03
AXML_TYPE_BOOLEAN = 0x12

RES_ATTR_LABEL = 0x01010001
RES_ATTR_NAME = 0x01010003
RES_ATTR_ALLOW_BACKUP = 0x01010280
RES_ATTR_FULL_BACKUP_CONTENT = 0x010104EB
RES_ATTR_DATA_EXTRACTION_RULES = 0x0101063E

PLAY_FORBIDDEN_PERMISSIONS = (
    "android.permission.MANAGE_EXTERNAL_STORAGE",
    "android.permission.READ_EXTERNAL_STORAGE",
    "android.permission.WRITE_EXTERNAL_STORAGE",
    "android.permission.USE_EXACT_ALARM",
)


@dataclass
class ManifestInfo:
    package: str | None = None
    permissions: list[str] = field(default_factory=list)
    request_legacy_external_storage: bool | None = None
    app_label: str | None = None
    app_label_is_ref: bool = False
    # Android's own backup: the plugin's manifest names res/xml rules that leave out the
    # keychain's secrets (<dataDir>/.brulion-keystore), downloaded models (<dataDir>/models),
    # and per-notebook device state (<dataDir>/vaults).
    allow_backup: bool | None = None
    full_backup_content_is_ref: bool = False
    data_extraction_rules_is_ref: bool = False


def decode_utf8_len(data: bytes, off: int, limit: int) -> tuple[int, int]:
    if off >= limit:
        raise ValueError("truncated UTF-8 string length in AXML")
    b0 = data[off]
    if b0 & 0x80:
        if off + 1 >= limit:
            raise ValueError("truncated 2-byte UTF-8 string length in AXML")
        return ((b0 & 0x7F) << 8) | data[off + 1], off + 2
    return b0, off + 1


def decode_utf16_len(data: bytes, off: int, limit: int) -> tuple[int, int]:
    if off + 2 > limit:
        raise ValueError("truncated UTF-16 string length in AXML")
    u0 = struct.unpack_from("<H", data, off)[0]
    if u0 & 0x8000:
        if off + 4 > limit:
            raise ValueError("truncated 4-byte UTF-16 string length in AXML")
        u1 = struct.unpack_from("<H", data, off + 2)[0]
        return ((u0 & 0x7FFF) << 16) | u1, off + 4
    return u0, off + 2


def parse_axml_manifest(data: bytes) -> ManifestInfo:
    if len(data) < 8:
        raise ValueError("malformed binary AndroidManifest.xml (too short)")
    kind, header_size, total_size = struct.unpack_from("<HHI", data, 0)
    if kind != AXML_FILE or header_size < 8 or total_size < header_size or total_size > len(data):
        raise ValueError("malformed binary AndroidManifest.xml header")

    strings: list[str] = []
    resource_ids: tuple[int, ...] = ()
    info = ManifestInfo()
    stack: list[str] = []

    def get_str(idx: int) -> str:
        if idx == AXML_NONE:
            return ""
        if idx >= len(strings):
            raise ValueError(f"malformed AXML string index {idx}")
        return strings[idx]

    pos = header_size
    while pos < total_size:
        if pos + 8 > total_size:
            raise ValueError("malformed truncated AXML chunk header")
        ckind, chdr, csize = struct.unpack_from("<HHI", data, pos)
        if csize < 8 or chdr < 8 or chdr > csize or pos + csize > total_size:
            raise ValueError("malformed AXML chunk bounds")
        cend = pos + csize

        if ckind == AXML_STRING_POOL:
            if chdr < 28 or csize < 28:
                raise ValueError("malformed AXML string pool header")
            string_count, _, flags, strings_start, _ = struct.unpack_from("<IIIII", data, pos + 8)
            if pos + chdr + string_count * 4 > cend or pos + strings_start > cend:
                raise ValueError("malformed AXML string pool offsets")
            is_utf8 = bool(flags & AXML_UTF8_FLAG)
            sbase = pos + strings_start
            strings = []
            for i in range(string_count):
                rel = struct.unpack_from("<I", data, pos + chdr + i * 4)[0]
                off = sbase + rel
                if off > cend:
                    raise ValueError("malformed AXML string entry offset")
                if is_utf8:
                    _, off = decode_utf8_len(data, off, cend)
                    byte_len, off = decode_utf8_len(data, off, cend)
                    if off + byte_len > cend:
                        raise ValueError("malformed truncated UTF-8 string in AXML")
                    strings.append(data[off : off + byte_len].decode("utf-8", errors="replace"))
                else:
                    char_len, off = decode_utf16_len(data, off, cend)
                    byte_len = char_len * 2
                    if off + byte_len > cend:
                        raise ValueError("malformed truncated UTF-16 string in AXML")
                    strings.append(data[off : off + byte_len].decode("utf-16-le", errors="replace"))
        elif ckind == AXML_RESOURCE_MAP:
            resource_ids = struct.unpack_from(f"<{(csize - chdr) // 4}I", data, pos + chdr)
        elif ckind == AXML_START_ELEMENT:
            body = pos + chdr
            if body + 20 > cend:
                raise ValueError("malformed AXML start element")
            _, name_idx, attr_start, attr_size, attr_count = struct.unpack_from("<IIHHH", data, body)
            if attr_count > 0 and (attr_size < 20 or body + attr_start + attr_count * attr_size > cend):
                raise ValueError("malformed AXML element attributes")
            tag = get_str(name_idx)
            depth = len(stack)
            for i in range(attr_count):
                aoff = body + attr_start + i * attr_size
                a_ns, a_name, a_raw, _, _, tv_type, tv_data = struct.unpack_from("<IIIHBBI", data, aoff)
                ns_str = get_str(a_ns)
                name_str = get_str(a_name)
                res_id = resource_ids[a_name] if a_name < len(resource_ids) else 0

                def attr_str_val() -> str | None:
                    if tv_type == AXML_TYPE_STRING:
                        return get_str(tv_data)
                    if a_raw != AXML_NONE:
                        return get_str(a_raw)
                    return None

                if depth == 0 and tag == "manifest":
                    if not ns_str and name_str == "package":
                        info.package = attr_str_val()
                elif depth == 1 and stack[0] == "manifest":
                    if tag in ("uses-permission", "uses-permission-sdk-23"):
                        if res_id == RES_ATTR_NAME or (ns_str == ANDROID_NS and name_str == "name"):
                            perm = attr_str_val()
                            if perm:
                                info.permissions.append(perm)
                    elif tag == "application":
                        if res_id == RES_ATTR_LABEL or (ns_str == ANDROID_NS and name_str == "label"):
                            if tv_type == AXML_TYPE_REFERENCE:
                                info.app_label_is_ref = True
                            else:
                                info.app_label = attr_str_val()
                        elif ns_str == ANDROID_NS and name_str == "requestLegacyExternalStorage":
                            if tv_type == AXML_TYPE_BOOLEAN:
                                info.request_legacy_external_storage = tv_data != 0
                            else:
                                sv = attr_str_val()
                                if sv is not None:
                                    info.request_legacy_external_storage = sv.lower() == "true"
                        elif res_id == RES_ATTR_ALLOW_BACKUP or (ns_str == ANDROID_NS and name_str == "allowBackup"):
                            if tv_type == AXML_TYPE_BOOLEAN:
                                info.allow_backup = tv_data != 0
                            else:
                                sv = attr_str_val()
                                if sv is not None:
                                    info.allow_backup = sv.lower() == "true"
                        elif res_id == RES_ATTR_FULL_BACKUP_CONTENT or (
                            ns_str == ANDROID_NS and name_str == "fullBackupContent"
                        ):
                            info.full_backup_content_is_ref = tv_type == AXML_TYPE_REFERENCE
                        elif res_id == RES_ATTR_DATA_EXTRACTION_RULES or (
                            ns_str == ANDROID_NS and name_str == "dataExtractionRules"
                        ):
                            info.data_extraction_rules_is_ref = tv_type == AXML_TYPE_REFERENCE
            stack.append(tag)
        elif ckind == AXML_END_ELEMENT:
            if stack:
                stack.pop()
        pos = cend

    return info


def pb_read_varint(buf: bytes, pos: int) -> tuple[int, int]:
    shift = 0
    val = 0
    while True:
        if pos >= len(buf) or shift >= 70:
            raise ValueError("malformed protobuf varint")
        b = buf[pos]
        pos += 1
        val |= (b & 0x7F) << shift
        if not (b & 0x80):
            return val, pos
        shift += 7


def pb_iter_fields(buf: bytes):
    pos = 0
    n = len(buf)
    while pos < n:
        tag, pos = pb_read_varint(buf, pos)
        field_no = tag >> 3
        wire_type = tag & 7
        if field_no == 0:
            raise ValueError("malformed protobuf field number 0")
        if wire_type == 0:
            val, pos = pb_read_varint(buf, pos)
            yield field_no, wire_type, val
        elif wire_type == 1:
            if pos + 8 > n:
                raise ValueError("malformed truncated protobuf fixed64")
            yield field_no, wire_type, buf[pos : pos + 8]
            pos += 8
        elif wire_type == 2:
            length, pos = pb_read_varint(buf, pos)
            if pos + length > n:
                raise ValueError("malformed truncated protobuf length-delimited field")
            yield field_no, wire_type, buf[pos : pos + length]
            pos += length
        elif wire_type == 5:
            if pos + 4 > n:
                raise ValueError("malformed truncated protobuf fixed32")
            yield field_no, wire_type, buf[pos : pos + 4]
            pos += 4
        else:
            raise ValueError(f"malformed protobuf wire type {wire_type}")


def pb_parse_item(buf: bytes) -> tuple[bool, str | None, bool | None]:
    is_ref = False
    str_val: str | None = None
    bool_val: bool | None = None
    for fno, wtype, val in pb_iter_fields(buf):
        if fno == 1 and wtype == 2:
            is_ref = True
        elif fno in (2, 3) and wtype == 2:
            for sfno, swtype, sval in pb_iter_fields(val):
                if sfno == 1 and swtype == 2:
                    str_val = sval.decode("utf-8", errors="replace")
        elif fno == 7 and wtype == 2:
            for pfno, pwtype, pval in pb_iter_fields(val):
                if pfno == 8 and pwtype == 0:
                    bool_val = pval != 0
    return is_ref, str_val, bool_val


def pb_parse_attr(buf: bytes) -> tuple[str, str, str, int, bool, str | None, bool | None]:
    ns = ""
    name = ""
    raw_val = ""
    res_id = 0
    is_ref = False
    item_str: str | None = None
    item_bool: bool | None = None
    for fno, wtype, val in pb_iter_fields(buf):
        if fno == 1 and wtype == 2:
            ns = val.decode("utf-8", errors="replace")
        elif fno == 2 and wtype == 2:
            name = val.decode("utf-8", errors="replace")
        elif fno == 3 and wtype == 2:
            raw_val = val.decode("utf-8", errors="replace")
        elif fno == 5 and wtype == 0:
            res_id = val
        elif fno == 6 and wtype == 2:
            is_ref, item_str, item_bool = pb_parse_item(val)
    return ns, name, raw_val, res_id, is_ref, item_str, item_bool


def pb_parse_element(buf: bytes) -> tuple[str, list[tuple], list[bytes]]:
    tag = ""
    attrs: list[tuple] = []
    children: list[bytes] = []
    for fno, wtype, val in pb_iter_fields(buf):
        if fno == 3 and wtype == 2:
            tag = val.decode("utf-8", errors="replace")
        elif fno == 4 and wtype == 2:
            attrs.append(pb_parse_attr(val))
        elif fno == 5 and wtype == 2:
            for cfno, cwtype, cval in pb_iter_fields(val):
                if cfno == 1 and cwtype == 2:
                    children.append(cval)
    return tag, attrs, children


def parse_pb_manifest(data: bytes) -> ManifestInfo:
    if not data:
        raise ValueError("malformed empty protobuf AndroidManifest.xml")
    root_el: bytes | None = None
    for fno, wtype, val in pb_iter_fields(data):
        if fno == 1 and wtype == 2:
            root_el = val
    if root_el is None:
        raise ValueError("malformed protobuf AndroidManifest.xml: missing root XmlElement")

    tag, attrs, children = pb_parse_element(root_el)
    if tag != "manifest":
        raise ValueError(f"malformed protobuf AndroidManifest.xml: expected <manifest>, got <{tag}>")

    info = ManifestInfo()
    for ns, name, raw_val, _, _, item_str, _ in attrs:
        if not ns and name == "package":
            val = raw_val or item_str
            if val:
                info.package = val

    for child_buf in children:
        ctag, cattrs, _ = pb_parse_element(child_buf)
        if ctag in ("uses-permission", "uses-permission-sdk-23"):
            for ns, name, raw_val, res_id, _, item_str, _ in cattrs:
                if res_id == RES_ATTR_NAME or (ns == ANDROID_NS and name == "name"):
                    perm = raw_val or item_str
                    if perm:
                        info.permissions.append(perm)
        elif ctag == "application":
            for ns, name, raw_val, res_id, is_ref, item_str, item_bool in cattrs:
                if res_id == RES_ATTR_LABEL or (ns == ANDROID_NS and name == "label"):
                    if is_ref:
                        info.app_label_is_ref = True
                    else:
                        val = raw_val or item_str
                        if val is not None and val != "":
                            info.app_label = val
                elif ns == ANDROID_NS and name == "requestLegacyExternalStorage":
                    if item_bool is not None:
                        info.request_legacy_external_storage = item_bool
                    elif raw_val:
                        info.request_legacy_external_storage = raw_val.lower() == "true"
                elif res_id == RES_ATTR_ALLOW_BACKUP or (ns == ANDROID_NS and name == "allowBackup"):
                    if item_bool is not None:
                        info.allow_backup = item_bool
                    elif raw_val:
                        info.allow_backup = raw_val.lower() == "true"
                elif res_id == RES_ATTR_FULL_BACKUP_CONTENT or (ns == ANDROID_NS and name == "fullBackupContent"):
                    info.full_backup_content_is_ref = is_ref
                elif res_id == RES_ATTR_DATA_EXTRACTION_RULES or (ns == ANDROID_NS and name == "dataExtractionRules"):
                    info.data_extraction_rules_is_ref = is_ref
    return info


parser = argparse.ArgumentParser(description="Verify APK/AAB AndroidManifest.xml package ID, label, and Play rules")
parser.add_argument("--kind", choices=("apk", "aab"), required=True)
parser.add_argument("--path", type=Path, required=True)
parser.add_argument("--expected-package", required=True)
parser.add_argument("--expected-label", default="")
parser.add_argument("--play", action="store_true")
args = parser.parse_args()

member = "base/manifest/AndroidManifest.xml" if args.kind == "aab" else "AndroidManifest.xml"
try:
    with zipfile.ZipFile(args.path) as zf:
        raw = zf.read(member)
except (OSError, KeyError, zipfile.BadZipFile) as err:
    print(f"error: {args.path}: cannot read {member} ({err})", file=sys.stderr)
    sys.exit(1)

try:
    info = parse_pb_manifest(raw) if args.kind == "aab" else parse_axml_manifest(raw)
except ValueError as err:
    print(f"error: {args.path}: {err}", file=sys.stderr)
    sys.exit(1)

if not info.package:
    print(f"error: {args.path}: AndroidManifest.xml is missing manifest package attribute", file=sys.stderr)
    sys.exit(1)
if info.package != args.expected_package:
    print(
        f"error: {args.path}: manifest package ID is {info.package!r}, expected {args.expected_package!r}",
        file=sys.stderr,
    )
    sys.exit(1)

if args.expected_label:
    if info.app_label_is_ref or info.app_label is None:
        print(
            f"error: {args.path}: application android:label is not an explicit string literal "
            f"(expected {args.expected_label!r})",
            file=sys.stderr,
        )
        sys.exit(1)
    if info.app_label != args.expected_label:
        print(
            f"error: {args.path}: application android:label is {info.app_label!r}, expected {args.expected_label!r}",
            file=sys.stderr,
        )
        sys.exit(1)

# Every package, Play or not: Android's own backup and the transfer to a new phone follow the
# plugin's res/xml rules, which leave out the keychain's secrets (<dataDir>/.brulion-keystore),
# downloaded models (<dataDir>/models), and per-notebook device state (<dataDir>/vaults).
# Android 12+ reads dataExtractionRules and still transfers data between devices when
# allowBackup="false", so it is required always; fullBackupContent (Android 11 and older) unless
# backups are off altogether.
missing_rules = []
if not info.data_extraction_rules_is_ref:
    missing_rules.append("android:dataExtractionRules")
if info.allow_backup is not False and not info.full_backup_content_is_ref:
    missing_rules.append("android:fullBackupContent")
if missing_rules:
    print(
        f"error: {args.path}: application lacks {' and '.join(missing_rules)} naming the res/xml backup rules: "
        "Android's backup would take the keychain's secrets (.brulion-keystore) and per-notebook device state (vaults)",
        file=sys.stderr,
    )
    sys.exit(1)

if args.play:
    forbidden = sorted(set(info.permissions) & set(PLAY_FORBIDDEN_PERMISSIONS))
    if forbidden:
        print(
            f"error: {args.path}: Google Play package declares forbidden permission(s): {', '.join(forbidden)}",
            file=sys.stderr,
        )
        sys.exit(1)
    if info.request_legacy_external_storage is True:
        print(
            f"error: {args.path}: Google Play package sets android:requestLegacyExternalStorage=true",
            file=sys.stderr,
        )
        sys.exit(1)
PY
}

verify_backup_rules() {
  local xml_dir=${1:-src-tauri/plugins/brulion-android/android/src/main/res/xml}
  python3 - "$xml_dir" <<'PY'
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

REQUIRED_ROOT_EXCLUDES = (".brulion-keystore", "models", "vaults")

xml_dir = Path(sys.argv[1])
full_path = xml_dir / "brulion_backup_rules.xml"
extract_path = xml_dir / "brulion_data_extraction_rules.xml"

for path in (full_path, extract_path):
    if not path.is_file():
        print(f"error: missing Android backup rules file: {path}", file=sys.stderr)
        sys.exit(1)


def parse_xml(path: Path) -> ET.Element:
    try:
        return ET.parse(path).getroot()
    except ET.ParseError as err:
        print(f"error: malformed XML in {path}: {err}", file=sys.stderr)
        sys.exit(1)


def check_section(path: Path, section: ET.Element, label: str) -> None:
    if section.find("include") is not None:
        print(
            f"error: {path}: {label} must not contain <include> rules (they override default exclusions)",
            file=sys.stderr,
        )
        sys.exit(1)
    excluded = {
        (el.attrib.get("domain", ""), el.attrib.get("path", ""))
        for el in section.findall("exclude")
    }
    missing = [p for p in REQUIRED_ROOT_EXCLUDES if ("root", p) not in excluded]
    if missing:
        print(
            f"error: {path}: {label} must exclude domain=\"root\" path(s): {', '.join(missing)}",
            file=sys.stderr,
        )
        sys.exit(1)


full_root = parse_xml(full_path)
if full_root.tag != "full-backup-content":
    print(f"error: {full_path}: expected <full-backup-content>, got <{full_root.tag}>", file=sys.stderr)
    sys.exit(1)
check_section(full_path, full_root, "<full-backup-content>")

extract_root = parse_xml(extract_path)
if extract_root.tag != "data-extraction-rules":
    print(f"error: {extract_path}: expected <data-extraction-rules>, got <{extract_root.tag}>", file=sys.stderr)
    sys.exit(1)
cloud = extract_root.find("cloud-backup")
if cloud is None:
    print(f"error: {extract_path}: missing <cloud-backup> section", file=sys.stderr)
    sys.exit(1)
if cloud.attrib.get("disableIfNoEncryptionCapabilities") != "true":
    print(
        f'error: {extract_path}: <cloud-backup> must set disableIfNoEncryptionCapabilities="true"',
        file=sys.stderr,
    )
    sys.exit(1)
check_section(extract_path, cloud, "<cloud-backup>")

transfer = extract_root.find("device-transfer")
if transfer is None:
    print(f"error: {extract_path}: missing <device-transfer> section", file=sys.stderr)
    sys.exit(1)
check_section(extract_path, transfer, "<device-transfer>")
PY
}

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

  info "Brulion $VERSION for Android / Tauri v2 — package ($EXPECTED_PACKAGE_ID, SDK $ANDROID_HOME)"

  python3 "$HELPERS" restore-local-plugins --gen-dir "$GEN" --repo-root "$ROOT"
  stage_jnilibs
  configure_signing
  # Each ABI flavor takes its versionCode from tauri.properties (written by the prepare stage).
  python3 "$HELPERS" patch-version-codes --gradle "$GEN/app/build.gradle.kts"
  python3 "$HELPERS" patch-main-activity --manifest "$GEN/app/src/main/AndroidManifest.xml"

  # Replace or remove applicationIdSuffix and brulionLabel on every run so a reused
  # src-tauri/gen/android never keeps a stale suffix/label across flavor switches.
  if [[ -n $EFFECTIVE_ID_SUFFIX || -n $EFFECTIVE_LABEL ]]; then
    info "Configuring Android flavor (package=$EXPECTED_PACKAGE_ID, label=${EFFECTIVE_LABEL:-default})"
  fi
  patch_gradle_flavor "$GEN/app/build.gradle.kts" "$EFFECTIVE_ID_SUFFIX" "$EFFECTIVE_LABEL"
  apply_release_manifest_overlays "$GEN" "$PLAY_MODE" "$EFFECTIVE_LABEL"
  verify_backup_rules || die "Android backup rules verification failed"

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

    local aab_manifest_args=(
      --kind aab
      --path "$aab"
      --expected-package "$EXPECTED_PACKAGE_ID"
    )
    if [[ -n $EFFECTIVE_LABEL ]]; then
      aab_manifest_args+=(--expected-label "$EFFECTIVE_LABEL")
    fi
    if [[ $PLAY_MODE == 1 ]]; then
      aab_manifest_args+=(--play)
    fi
    verify_package_manifest "${aab_manifest_args[@]}" || die "AAB manifest verification failed for $aab"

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

    local apk_manifest_args=(
      --kind apk
      --path "$apk"
      --expected-package "$EXPECTED_PACKAGE_ID"
    )
    if [[ -n $EFFECTIVE_LABEL ]]; then
      apk_manifest_args+=(--expected-label "$EFFECTIVE_LABEL")
    fi
    if [[ $PLAY_MODE == 1 ]]; then
      apk_manifest_args+=(--play)
    fi
    verify_package_manifest "${apk_manifest_args[@]}" || die "APK manifest verification failed for $apk"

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

  if [[ $split_abi == 1 && ${#final_apks[@]} != "${#apk_targets[@]}" ]]; then
    die "expected ${#apk_targets[@]} split APK(s) for (${apk_targets[*]}), produced ${#final_apks[@]}: ${final_apks[*]}"
  fi

  if [[ -n ${GITHUB_OUTPUT:-} ]]; then
    {
      echo "version=$VERSION"
      echo "apk=$primary_apk"
      echo "apks=${final_apks[*]}"
      echo "aab=$final_aab"
      echo "signing=$SIGNING"
      echo "package_id=$EXPECTED_PACKAGE_ID"
    } >>"$GITHUB_OUTPUT"
  fi

  info "Done"
  local sum_files=() f
  for f in "${final_apks[@]}"; do
    sum_files+=("$(basename -- "$f")")
  done
  [[ -n $final_aab ]] && sum_files+=("$(basename -- "$final_aab")")
  (cd "$OUT_DIR" && sha256sum -- "${sum_files[@]}")
  echo "Package ID: $EXPECTED_PACKAGE_ID"
  local i
  for i in "${!final_apks[@]}"; do
    echo "APK: $ROOT/${final_apks[$i]} (versionCode ${final_codes[$i]})"
  done
  [[ -z $final_aab ]] || echo "AAB: $ROOT/$final_aab"
}

main() {
  ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
  cd "$ROOT"

  GEN=src-tauri/gen/android
  OUT_DIR=dist-android-tauri
  LIBS_OUT=${BRULION_ANDROID_LIBS_OUT:-dist-android-libs}
  PREBUILT_LIBS=${BRULION_ANDROID_PREBUILT_LIBS:-dist-android-libs}
  KS_PROPS=$GEN/keystore.properties
  THROWAWAY_KS=$GEN/brulion-throwaway.jks
  HELPERS=scripts/tauri-android-helpers.py

  trap cleanup EXIT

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

  command -v python3 >/dev/null || die "python3 is not installed"

  eval "$(python3 - <<'PY'
import json, shlex, tomllib
conf = json.load(open("src-tauri/tauri.conf.json", encoding="utf-8"))
cargo = tomllib.load(open("src-tauri/Cargo.toml", "rb"))
version = conf.get("version", "")
identifier = conf.get("identifier", "")
product_name = conf.get("productName", "Brulion")
min_sdk = conf.get("bundle", {}).get("android", {}).get("minSdkVersion", 24)
lib_name = cargo.get("lib", {}).get("name", "brulion_lib")
print(f"VERSION={shlex.quote(str(version))}")
print(f"APP_IDENTIFIER={shlex.quote(str(identifier))}")
print(f"APP_PRODUCT_NAME={shlex.quote(str(product_name))}")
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
  resolve_flavor_config
  if [[ $e2e == 1 ]]; then
    [[ $build_aab != 1 ]] || die "BRULION_ANDROID_E2E=1 builds test APKs only (unset BRULION_ANDROID_AAB)"
    [[ $PLAY_MODE != 1 ]] || die "BRULION_ANDROID_E2E=1 cannot be combined with BRULION_ANDROID_PLAY=1"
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

  local target
  for target in "${apk_targets[@]}"; do
    add_unique_target "$target"
  done
  if [[ $build_aab == 1 ]]; then
    for target in "${aab_targets[@]}"; do
      add_unique_target "$target"
    done
  fi

  config_overlay_args=()
  if ((${#config_overlays[@]} > 0)); then
    local ov
    for ov in "${config_overlays[@]}"; do
      config_overlay_args+=(--config "$ov")
    done
  fi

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
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
  main "$@"
fi
