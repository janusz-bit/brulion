#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Helpers for fast, staged Tauri v2 Android builds (local and GitHub Actions).

Subcommands:
  deps-hash              SHA-256 of external Cargo.lock dependencies + toolchain + release profile
                         (ignores local workspace version bumps so release tags keep warm caches).
  write-metadata         Generate app/tauri.properties (versionName, the universal versionCode and
                         one versionCode per ABI flavor) and app/src/main/assets/tauri.conf.json
                         matching `tauri android build`.
  version-code           Print the Android versionCode of a version (--version X.Y.Z, else the
                         Tauri config's) for one ABI (--abi, default: universal).
  apk-version-code       Print the versionCode an APK's manifest says (not for an .aab: its
                         manifest is not binary XML).
  apk-codes              For each brulion-X.Y.Z-<abi>.apk print "<versionCode> <version> <abi>
                         <universal versionCode> <shared versionCode>"; fails when a name is
                         another or an APK's versionCode is neither its ABI's nor the shared one
                         of a release up to 0.48.0 (scripts/fdroid-repo.sh).
  patch-version-codes    Make the generated app/build.gradle.kts give each ABI flavor its
                         versionCode from tauri.properties. Idempotent.
  relocate-plugins       Make src-tauri/gen/android/tauri.settings.gradle portable across CI runners
                         by vendoring Cargo-registry Android plugin dirs into gen/android/tauri-plugins/.
  restore-local-plugins  Restore .tauri/tauri-api for repo-local Android plugins on the package runner.
  verify-package         Verify ABIs (and optional .so DEFLATE compression) inside a built APK or AAB,
                         and that WebView debugging is compiled in only where asked for
                         (--webview-debugging forbid|require; release builds forbid it).

Android versionCode = (major*1000000 + minor*1000 + patch) * 10 + the ABI's digit: 0 the package
with every ABI (the .aab, a multi-ABI APK), 1 armeabi-v7a, 2 arm64-v8a, 3 x86, 4 x86_64. So the
APKs of one release have a versionCode each and a repository (Brulion's own F-Droid one,
scripts/fdroid-repo.sh) lists them side by side; see ABI_VERSION_DIGITS below.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import sys
import tempfile
import tomllib
import zipfile
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_LOCK = REPO_ROOT / "src-tauri" / "Cargo.lock"
DEFAULT_TOOLCHAIN = REPO_ROOT / "src-tauri" / "rust-toolchain.toml"
DEFAULT_MANIFEST = REPO_ROOT / "src-tauri" / "Cargo.toml"
DEFAULT_TAURI_CONF = REPO_ROOT / "src-tauri" / "tauri.conf.json"
DEFAULT_ANDROID_CONF = REPO_ROOT / "src-tauri" / "tauri.android.conf.json"
DEFAULT_GEN_DIR = REPO_ROOT / "src-tauri" / "gen" / "android"

PROJECT_DIR_RE = re.compile(
    r"""^(?P<prefix>[ \t]*project\(\s*':(?P<name>[^']+)'\s*\)\.projectDir\s*=\s*new\s+File\()(?P<arg>.*)\)(?P<suffix>[ \t]*)$"""
)
SEMVER_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)(?:[-+].*)?$")

# The last decimal digit of a versionCode names the ABI. On a device that runs two ABIs (arm64-v8a
# and armeabi-v7a, x86_64 and x86) a client takes the highest versionCode it can install, so the
# 64-bit ABI of each pair has the higher digit. "universal" is the package with every ABI.
# Releases up to 0.48.0 gave all their packages one code, major*1000000 + minor*1000 + patch
# (48000): the lowest code of any later version (0.48.1: 480010) is above every one of them, and
# each version's codes are above all codes of the version before, so whatever is installed — any
# ABI's APK or the .aab — is updated by any package of a later version.
ABI_VERSION_DIGITS = {"universal": 0, "armeabi-v7a": 1, "arm64-v8a": 2, "x86": 3, "x86_64": 4}
# The ABI product flavors of the generated Gradle project (buildSrc's RustPlugin.kt); its
# "universal" flavor keeps defaultConfig's versionCode, tauri.android.versionCode.
GRADLE_FLAVOR_ABIS = {"arm": "armeabi-v7a", "arm64": "arm64-v8a", "x86": "x86", "x86_64": "x86_64"}
MAX_VERSION_CODE = 2_100_000_000  # Android's (and Google Play's) limit
# tauri.properties: "<key>.<flavor>=<versionCode>", written by write-metadata and read by the block
# patch-version-codes adds to app/build.gradle.kts.
VERSION_CODE_KEY = "brulion.android.versionCode"


def atomic_write(path: Path, data: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as fh:
            fh.write(data)
        os.chmod(tmp, 0o644)
        os.replace(tmp, path)
    except BaseException:
        if os.path.exists(tmp):
            os.unlink(tmp)
        raise


def json_merge_patch(target: Any, patch: Any) -> Any:
    """RFC 7396 JSON Merge Patch (same merge semantics as Tauri CLI config overlays)."""
    if not isinstance(patch, dict):
        return patch
    result = dict(target) if isinstance(target, dict) else {}
    for key, value in patch.items():
        if value is None:
            result.pop(key, None)
        else:
            result[key] = json_merge_patch(result.get(key), value)
    return result


def parse_config_overlay(raw: str) -> Any:
    candidate = Path(raw)
    if candidate.is_file():
        return json.loads(candidate.read_text(encoding="utf-8"))
    try:
        return json.loads(raw)
    except json.JSONDecodeError as err:
        raise ValueError(f"--config value {raw!r} is neither an existing JSON file nor valid JSON: {err}") from err


def compute_deps_hash(lock_path: Path, toolchain_path: Path, manifest_path: Path) -> str:
    """Hash external Cargo.lock packages + rust-toolchain + release profile + [lib]."""
    lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    external_pkgs = sorted(
        (
            pkg.get("name", ""),
            pkg.get("version", ""),
            pkg.get("source", ""),
            pkg.get("checksum", ""),
        )
        for pkg in lock.get("package", [])
        if "source" in pkg
    )
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    payload = {
        "external_packages": external_pkgs,
        "toolchain": toolchain_path.read_text(encoding="utf-8").strip() if toolchain_path.is_file() else "",
        "profile_release": manifest.get("profile", {}).get("release", {}),
        "lib": manifest.get("lib", {}),
    }
    encoded = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def shared_version_code(version: str) -> int:
    """major*1000000 + minor*1000 + patch: the versionCode of every package of a release up to 0.48.0."""
    m = SEMVER_RE.match(version.strip())
    if not m:
        raise ValueError(f"cannot derive Android versionCode from version {version!r}")
    major, minor, patch = (int(m.group(i)) for i in (1, 2, 3))
    if minor >= 1000 or patch >= 1000:
        raise ValueError(f"minor and patch of {version!r} must be below 1000 (they are three digits of the versionCode)")
    return major * 1_000_000 + minor * 1_000 + patch


def version_code(version: str, abi: str = "universal") -> int:
    """The versionCode of the version's package for one ABI (see ABI_VERSION_DIGITS)."""
    if abi not in ABI_VERSION_DIGITS:
        raise ValueError(f"unknown Android ABI {abi!r} (expected one of: {', '.join(ABI_VERSION_DIGITS)})")
    code = shared_version_code(version) * 10 + ABI_VERSION_DIGITS[abi]
    if not (1 <= code <= MAX_VERSION_CODE):
        raise ValueError(f"derived Android versionCode {code} from {version!r} is out of range (1..={MAX_VERSION_CODE})")
    return code


def compute_version_code(config: dict[str, Any], abi: str = "universal") -> int:
    """The config's versionCode for one ABI; an explicit bundle.android.versionCode is taken as it is."""
    if abi not in ABI_VERSION_DIGITS:
        raise ValueError(f"unknown Android ABI {abi!r} (expected one of: {', '.join(ABI_VERSION_DIGITS)})")
    android_cfg = config.get("bundle", {}).get("android", {})
    explicit = android_cfg.get("versionCode")
    if explicit is not None:
        code = int(explicit)
        if not (1 <= code <= MAX_VERSION_CODE):
            raise ValueError(f"bundle.android.versionCode {code} is out of range (1..={MAX_VERSION_CODE})")
        return code
    return version_code(str(config.get("version", "")), abi)


# Binary XML (AndroidManifest.xml inside an APK): chunk types and the resource id of
# android:versionCode. The resource map names the resource id of the string pool's first strings,
# and an attribute's name is an index into that pool.
AXML_FILE, AXML_RESOURCE_MAP, AXML_START_ELEMENT = 0x0003, 0x0180, 0x0102
AXML_VERSION_CODE = 0x0101021B
AXML_INT_TYPES = (0x10, 0x11)  # decimal and hexadecimal integers


def apk_version_code(path: Path) -> int:
    """The versionCode in the manifest of an APK: an attribute of its first element, <manifest>."""
    try:
        with zipfile.ZipFile(path) as zf:
            data = zf.read("AndroidManifest.xml")
    except (OSError, KeyError, zipfile.BadZipFile) as err:
        raise ValueError(f"{path}: no APK with an AndroidManifest.xml ({err})") from err
    try:
        kind, header_size, _ = struct.unpack_from("<HHI", data, 0)
        if kind != AXML_FILE:
            raise ValueError(f"{path}: AndroidManifest.xml is not binary XML")
        resource_ids: tuple[int, ...] = ()
        pos = header_size
        while pos < len(data):
            kind, header_size, size = struct.unpack_from("<HHI", data, pos)
            if size < 8 or pos + size > len(data):
                break
            if kind == AXML_RESOURCE_MAP:
                resource_ids = struct.unpack_from(f"<{(size - header_size) // 4}I", data, pos + header_size)
            elif kind == AXML_START_ELEMENT:
                # After the node's header: namespace, name, then the attributes' offset (from here),
                # size and count; an attribute is namespace, name, raw value, then a typed value.
                attrs = pos + header_size
                start, attr_size, count = struct.unpack_from("<HHH", data, attrs + 8)
                for i in range(count):
                    name, _, _, _, value_type, value = struct.unpack_from("<IIHBBI", data, attrs + start + i * attr_size + 4)
                    if name < len(resource_ids) and resource_ids[name] == AXML_VERSION_CODE:
                        if value_type not in AXML_INT_TYPES:
                            raise ValueError(f"{path}: android:versionCode is not a number")
                        return value
                break
            pos += size
    except struct.error as err:
        raise ValueError(f"{path}: AndroidManifest.xml is cut short or malformed ({err})") from err
    raise ValueError(f"{path}: no android:versionCode in AndroidManifest.xml")


def load_merged_config(
    tauri_conf: Path,
    android_conf: Path | None,
    config_overlays: list[str],
) -> tuple[dict[str, Any], dict[str, Any] | None]:
    merged = json.loads(tauri_conf.read_text(encoding="utf-8"))
    if android_conf is not None and android_conf.is_file():
        merged = json_merge_patch(merged, json.loads(android_conf.read_text(encoding="utf-8")))
    override_combined: dict[str, Any] | None = None
    for raw in config_overlays:
        overlay = parse_config_overlay(raw)
        merged = json_merge_patch(merged, overlay)
        override_combined = (
            overlay if override_combined is None else json_merge_patch(override_combined, overlay)
        )
    return merged, override_combined


def cmd_deps_hash(args: argparse.Namespace) -> int:
    print(compute_deps_hash(args.lock, args.toolchain, args.manifest))
    return 0


def cmd_write_metadata(args: argparse.Namespace) -> int:
    merged, _ = load_merged_config(args.tauri_conf, args.android_conf, args.config or [])
    version = str(merged.get("version", "")).strip()
    if not version:
        print("error: merged Tauri config has no version", file=sys.stderr)
        return 1
    try:
        universal_code = compute_version_code(merged)
        flavor_codes = {flavor: compute_version_code(merged, abi) for flavor, abi in GRADLE_FLAVOR_ABIS.items()}
    except ValueError as err:
        print(f"error: {err}", file=sys.stderr)
        return 1

    gen_dir: Path = args.gen_dir
    props_path = gen_dir / "app" / "tauri.properties"
    # The first three lines are the Tauri CLI's; the brulion.* ones are read by the block
    # patch-version-codes adds to app/build.gradle.kts, one per ABI flavor.
    props_content = "\n".join(
        [
            "// THIS IS AN AUTOGENERATED FILE. DO NOT EDIT THIS FILE DIRECTLY.",
            f"tauri.android.versionName={version}",
            f"tauri.android.versionCode={universal_code}",
            *(f"{VERSION_CODE_KEY}.{flavor}={code}" for flavor, code in sorted(flavor_codes.items())),
        ]
    )
    if not props_path.is_file() or props_path.read_text(encoding="utf-8") != props_content:
        atomic_write(props_path, props_content)

    assets_conf_path = gen_dir / "app" / "src" / "main" / "assets" / "tauri.conf.json"
    assets_conf_content = json.dumps(merged, separators=(",", ":"))
    if not assets_conf_path.is_file() or assets_conf_path.read_text(encoding="utf-8") != assets_conf_content:
        atomic_write(assets_conf_path, assets_conf_content)

    per_abi = " ".join(f"{GRADLE_FLAVOR_ABIS[flavor]}={code}" for flavor, code in sorted(flavor_codes.items()))
    print(f"Wrote Android metadata: versionName={version} versionCode={universal_code} ({per_abi})")
    return 0


def cmd_version_code(args: argparse.Namespace) -> int:
    try:
        if args.version is not None:
            code = version_code(args.version, args.abi)
        else:
            merged, _ = load_merged_config(args.tauri_conf, args.android_conf, args.config or [])
            code = compute_version_code(merged, args.abi)
    except ValueError as err:
        print(f"error: {err}", file=sys.stderr)
        return 1
    print(code)
    return 0


def cmd_apk_version_code(args: argparse.Namespace) -> int:
    try:
        print(apk_version_code(args.path))
    except ValueError as err:
        print(f"error: {err}", file=sys.stderr)
        return 1
    return 0


# The APKs scripts/tauri-android-build.sh writes for single ABIs (not the multi-ABI -tauri.apk,
# nor an end-to-end test's -e2e.apk).
APK_NAME_RE = re.compile(r"^brulion-(\d+\.\d+\.\d+)-(arm64-v8a|armeabi-v7a|x86_64|x86)\.apk$")


def cmd_apk_codes(args: argparse.Namespace) -> int:
    lines = []
    try:
        for path in args.paths:
            m = APK_NAME_RE.match(path.name)
            if not m:
                abis = ", ".join(abi for abi in ABI_VERSION_DIGITS if abi != "universal")
                raise ValueError(f"unexpected APK name {path.name} (brulion-X.Y.Z-<abi>.apk, <abi> one of {abis})")
            version, abi = m.groups()
            own, shared = version_code(version, abi), shared_version_code(version)
            code = apk_version_code(path)
            if code not in (own, shared):
                raise ValueError(
                    f"{path.name} has the versionCode {code}, its name says {own} "
                    f"(or {shared}, the one code of every ABI of a release up to 0.48.0)"
                )
            lines.append(f"{code} {version} {abi} {version_code(version)} {shared}")
    except ValueError as err:
        print(f"error: {err}", file=sys.stderr)
        return 1
    print("\n".join(lines))
    return 0


# Appended to the generated app/build.gradle.kts: the flavors exist by then (the "rust" plugin
# creates them when it is applied), and a flavor's versionCode goes before defaultConfig's. The
# block stands on its own — no import and no name of the template's: in a Gradle Kotlin script
# `java.util.Properties` does not even resolve (`java` is the Java plugin's extension there).
MARK_CODES_BEGIN = "// >>> brulion-abi-version-codes"
MARK_CODES_END = "// <<< brulion-abi-version-codes"
VERSION_CODES_BLOCK = (
    MARK_CODES_BEGIN + ": a versionCode per ABI flavor from tauri.properties (scripts/tauri-android-helpers.py)",
    "android {",
    '    val brulionVersionCodes = file("tauri.properties").takeIf { it.exists() }?.readLines().orEmpty()',
    f'        .filter {{ it.startsWith("{VERSION_CODE_KEY}.") }}',
    '        .associate { it.substringBefore("=").trim() to it.substringAfter("=").trim() }',
    "    productFlavors.configureEach {",
    f'        brulionVersionCodes["{VERSION_CODE_KEY}.$name"]?.toIntOrNull()?.let {{ versionCode = it }}',
    "    }",
    "}",
    MARK_CODES_END,
)


def cmd_patch_version_codes(args: argparse.Namespace) -> int:
    gradle: Path = args.gradle
    if not gradle.is_file():
        print(f"error: {gradle} not found", file=sys.stderr)
        return 1
    # newline="" keeps the file's own line endings.
    with open(gradle, encoding="utf-8", newline="") as fh:
        src = fh.read()
    eol = "\r\n" if "\r\n" in src else "\n"
    block = eol.join(VERSION_CODES_BLOCK)
    if MARK_CODES_BEGIN in src or MARK_CODES_END in src:
        begin, end = src.find(MARK_CODES_BEGIN), src.find(MARK_CODES_END)
        if src.count(MARK_CODES_BEGIN) != 1 or src.count(MARK_CODES_END) != 1 or begin > end:
            print(f"error: {gradle} has a broken brulion-abi-version-codes block (regenerate the Android project)", file=sys.stderr)
            return 1
        # A block of an earlier version of this script is replaced by today's.
        patched = src[:begin] + block + src[end + len(MARK_CODES_END) :]
        if patched == src:
            print(f"{gradle}: per-ABI versionCodes already patched in")
            return 0
    else:
        if src and not src.endswith(("\n", "\r")):
            src += eol
        patched = src + eol + block + eol
    atomic_write(gradle, patched)
    print(f"{gradle}: patched per-ABI versionCodes in")
    return 0


# Changes the page takes in by itself: without them Android ends the activity and its page and
# makes both anew (docs/ANDROID.md "A window made anew").
HANDLED_CONFIG_CHANGES = ("fontScale", "density")


def cmd_patch_main_activity(args: argparse.Namespace) -> int:
    """Adds HANDLED_CONFIG_CHANGES to MainActivity's configChanges in the generated manifest."""
    manifest: Path = args.manifest
    if not manifest.is_file():
        print(f"error: {manifest} not found", file=sys.stderr)
        return 1
    with open(manifest, encoding="utf-8", newline="") as fh:
        src = fh.read()
    activities = [m for m in re.finditer(r"<activity\b[^>]*>", src) if 'android:name=".MainActivity"' in m[0]]
    changes = [re.search(r'android:configChanges="([^"]*)"', m[0]) for m in activities]
    if len(changes) != 1 or changes[0] is None:
        print(f"error: {manifest} has no single MainActivity with android:configChanges", file=sys.stderr)
        return 1
    handled = changes[0][1].split("|")
    handled += [change for change in HANDLED_CONFIG_CHANGES if change not in handled]
    start = activities[0].start() + changes[0].start(1)
    patched = src[:start] + "|".join(handled) + src[start + len(changes[0][1]) :]
    if patched != src:
        atomic_write(manifest, patched)
    print(f"{manifest}: MainActivity handles {'|'.join(handled)}")
    return 0


def cmd_merge_overlays(args: argparse.Namespace) -> int:
    _, override = load_merged_config(args.tauri_conf, args.android_conf, args.config or [])
    if override is not None:
        print(json.dumps(override, separators=(",", ":")))
    return 0


def copy_android_tree(src: Path, dst: Path) -> None:
    if dst.exists():
        shutil.rmtree(dst)
    shutil.copytree(
        src,
        dst,
        symlinks=False,
        ignore=shutil.ignore_patterns("build", ".gradle", ".cxx"),
    )


def unquote_groovy_string(expr: str) -> str | None:
    s = expr.strip()
    if len(s) >= 2 and s[0] == '"' and s[-1] == '"':
        # Decode Groovy/Rust {:?} double-quoted path literal.
        return json.loads(s)
    if len(s) >= 2 and s[0] == "'" and s[-1] == "'":
        return s[1:-1].replace("\\'", "'").replace("\\\\", "\\")
    return None


def groovy_quote(value: str) -> str:
    return json.dumps(value)


def cmd_relocate_plugins(args: argparse.Namespace) -> int:
    gen_dir = args.gen_dir.resolve()
    repo_root = args.repo_root.resolve()
    app_id: str = args.app_identifier
    pkg_rel = Path(*app_id.split("."))

    required_files = [
        gen_dir / "tauri.settings.gradle",
        gen_dir / "app" / "tauri.build.gradle.kts",
        gen_dir / "app" / "proguard-tauri.pro",
        gen_dir / "app" / "tauri.properties",
        gen_dir / "app" / "src" / "main" / "assets" / "tauri.conf.json",
        gen_dir / "app" / "src" / "main" / "java" / pkg_rel / "generated" / "RustWebView.kt",
        gen_dir / "app" / "src" / "main" / "java" / pkg_rel / "generated" / "WryActivity.kt",
        gen_dir / "app" / "src" / "main" / "java" / pkg_rel / "generated" / "TauriActivity.kt",
    ]
    missing = [str(p) for p in required_files if not p.is_file()]
    if missing:
        print("error: missing generated Android project file(s):\n  " + "\n  ".join(missing), file=sys.stderr)
        return 1

    settings_path = gen_dir / "tauri.settings.gradle"
    lines = settings_path.read_text(encoding="utf-8").splitlines()

    parsed: list[tuple[int, str, Path, str, str]] = []
    tauri_android_src: Path | None = None

    for idx, line in enumerate(lines):
        m = PROJECT_DIR_RE.match(line)
        if not m:
            continue
        name = m.group("name")
        arg = m.group("arg")
        raw_path = unquote_groovy_string(arg)
        if raw_path is None:
            # Already rewritten to new File(settingsDir, ...)
            continue
        src = Path(raw_path).resolve()
        if not src.is_dir():
            print(f"error: Android plugin '{name}' directory does not exist: {src}", file=sys.stderr)
            return 1
        parsed.append((idx, name, src, m.group("prefix"), m.group("suffix")))
        if name == "tauri-android":
            tauri_android_src = src

    if not parsed:
        # Either already relocated or empty; verify tauri-plugins exists if settingsDir is used.
        if "settingsDir" in settings_path.read_text(encoding="utf-8"):
            print(f"{settings_path}: plugins already relocated")
            return 0
        print(f"error: no plugin projectDir entries found in {settings_path}", file=sys.stderr)
        return 1

    if tauri_android_src is None:
        print(f"error: ':tauri-android' projectDir not found in {settings_path}", file=sys.stderr)
        return 1

    plugins_root = gen_dir / "tauri-plugins"
    if plugins_root.exists():
        shutil.rmtree(plugins_root)
    plugins_root.mkdir(parents=True, exist_ok=True)

    local_manifest: dict[str, str] = {}

    for idx, name, src, prefix, suffix in parsed:
        try:
            rel_to_repo = src.relative_to(repo_root)
            is_local = True
        except ValueError:
            rel_to_repo = None
            is_local = False

        if is_local and rel_to_repo is not None:
            rel_from_gen = Path(os.path.relpath(src, gen_dir)).as_posix()
            lines[idx] = f"{prefix}settingsDir, {groovy_quote(rel_from_gen)}){suffix}"
            # Preserve local plugin's .tauri/tauri-api (copied by tauri-plugin build.rs) so the
            # package runner can restore it without running Cargo.
            local_tauri_api = src / ".tauri" / "tauri-api"
            api_src = local_tauri_api if local_tauri_api.is_dir() else tauri_android_src
            copy_android_tree(api_src, plugins_root / "_local" / name / "tauri-api")
            local_manifest[name] = rel_to_repo.as_posix()
        else:
            dest = plugins_root / name
            copy_android_tree(src, dest)
            if name != "tauri-android":
                plugin_api = dest / ".tauri" / "tauri-api"
                if not plugin_api.is_dir():
                    copy_android_tree(tauri_android_src, plugin_api)
            rel_from_gen = f"tauri-plugins/{name}"
            lines[idx] = f"{prefix}settingsDir, {groovy_quote(rel_from_gen)}){suffix}"

    if local_manifest:
        atomic_write(
            plugins_root / "_local" / "manifest.json",
            json.dumps(local_manifest, indent=2, sort_keys=True) + "\n",
        )

    atomic_write(settings_path, "\n".join(lines) + "\n")
    print(f"Relocated {len(parsed)} Android Gradle subprojects into {plugins_root}")
    return 0


def cmd_restore_local_plugins(args: argparse.Namespace) -> int:
    gen_dir = args.gen_dir.resolve()
    repo_root = args.repo_root.resolve()
    manifest_path = gen_dir / "tauri-plugins" / "_local" / "manifest.json"
    if not manifest_path.is_file():
        return 0
    manifest: dict[str, str] = json.loads(manifest_path.read_text(encoding="utf-8"))
    for name, rel_plugin_dir in sorted(manifest.items()):
        src = gen_dir / "tauri-plugins" / "_local" / name / "tauri-api"
        if not src.is_dir():
            print(f"error: exported local plugin tauri-api missing: {src}", file=sys.stderr)
            return 1
        dst = repo_root / rel_plugin_dir / ".tauri" / "tauri-api"
        copy_android_tree(src, dst)
        print(f"Restored {dst}")
    return 0


# wry calls `WebView.setWebContentsDebuggingEnabled` over JNI only when it is built with
# `debug_assertions` or the `devtools` feature (`src/android/main_pipe.rs`), so the method name is
# present in the main library exactly when the app's WebView can be inspected over CDP.
WEBVIEW_DEBUGGING_MARKER = b"setWebContentsDebuggingEnabled"


def cmd_verify_package(args: argparse.Namespace) -> int:
    pkg_path: Path = args.path
    if not pkg_path.is_file():
        print(f"error: package not found: {pkg_path}", file=sys.stderr)
        return 1
    expected = sorted(a.strip() for a in args.expected_abis.split(",") if a.strip()) if args.expected_abis else []
    prefix = "base/lib/" if args.kind == "aab" else "lib/"
    lib_name = args.lib_name

    with zipfile.ZipFile(pkg_path) as zf:
        infos = [
            info
            for info in zf.infolist()
            if info.filename.startswith(prefix) and info.filename.endswith(".so")
        ]
        main_libs = {
            info.filename: zf.read(info.filename)
            for info in infos
            if info.filename.endswith(f"/lib{lib_name}.so")
        }

    abis_with_main: set[str] = set()
    all_abis: set[str] = set()
    uncompressed_libs: list[str] = []
    debuggable_libs: list[str] = []
    plain_libs: list[str] = []

    for info in infos:
        rest = info.filename[len(prefix) :]
        parts = rest.split("/")
        if len(parts) < 2:
            continue
        abi, fname = parts[0], parts[-1]
        all_abis.add(abi)
        if fname == f"lib{lib_name}.so":
            abis_with_main.add(abi)
            data = main_libs[info.filename]
            (debuggable_libs if WEBVIEW_DEBUGGING_MARKER in data else plain_libs).append(info.filename)
        if args.expect_compressed and info.compress_type != zipfile.ZIP_DEFLATED:
            uncompressed_libs.append(info.filename)

    if not abis_with_main:
        print(f"error: {pkg_path} contains no {prefix}<abi>/lib{lib_name}.so", file=sys.stderr)
        return 1

    if expected:
        found = sorted(abis_with_main)
        if found != expected:
            print(
                f"error: {pkg_path} ABIs mismatch: expected {expected}, found {found}",
                file=sys.stderr,
            )
            return 1

    if uncompressed_libs:
        print(
            f"error: {pkg_path} expected DEFLATE-compressed .so files, found uncompressed: {uncompressed_libs}",
            file=sys.stderr,
        )
        return 1

    if args.webview_debugging == "forbid" and debuggable_libs:
        print(
            f"error: {pkg_path} has WebView debugging compiled in (tauri/devtools or a debug build): "
            f"{debuggable_libs}; only BRULION_ANDROID_E2E=1 builds may carry it",
            file=sys.stderr,
        )
        return 1
    if args.webview_debugging == "require" and plain_libs:
        print(
            f"error: {pkg_path} lacks WebView debugging (setWebContentsDebuggingEnabled): {plain_libs}; "
            "an end-to-end build needs the tauri/devtools feature",
            file=sys.stderr,
        )
        return 1

    if args.print_abi_tag:
        sorted_all = sorted(all_abis)
        print(sorted_all[0] if len(sorted_all) == 1 else "tauri")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Helpers for staged Tauri v2 Android builds")
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("deps-hash")
    p.add_argument("--lock", type=Path, default=DEFAULT_LOCK)
    p.add_argument("--toolchain", type=Path, default=DEFAULT_TOOLCHAIN)
    p.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST)
    p.set_defaults(func=cmd_deps_hash)

    p = sub.add_parser("write-metadata")
    p.add_argument("--gen-dir", type=Path, default=DEFAULT_GEN_DIR)
    p.add_argument("--tauri-conf", type=Path, default=DEFAULT_TAURI_CONF)
    p.add_argument("--android-conf", type=Path, default=DEFAULT_ANDROID_CONF)
    p.add_argument("--config", action="append", default=[])
    p.set_defaults(func=cmd_write_metadata)

    p = sub.add_parser("version-code")
    p.add_argument("--version", help="X.Y.Z (default: the version of the Tauri config)")
    p.add_argument("--abi", default="universal", help=f"one of: {', '.join(ABI_VERSION_DIGITS)}")
    p.add_argument("--tauri-conf", type=Path, default=DEFAULT_TAURI_CONF)
    p.add_argument("--android-conf", type=Path, default=DEFAULT_ANDROID_CONF)
    p.add_argument("--config", action="append", default=[])
    p.set_defaults(func=cmd_version_code)

    p = sub.add_parser("apk-version-code")
    p.add_argument("path", type=Path)
    p.set_defaults(func=cmd_apk_version_code)

    p = sub.add_parser("apk-codes")
    p.add_argument("paths", type=Path, nargs="+")
    p.set_defaults(func=cmd_apk_codes)

    p = sub.add_parser("patch-version-codes")
    p.add_argument("--gradle", type=Path, default=DEFAULT_GEN_DIR / "app" / "build.gradle.kts")
    p.set_defaults(func=cmd_patch_version_codes)

    p = sub.add_parser("patch-main-activity")
    p.add_argument("--manifest", type=Path, default=DEFAULT_GEN_DIR / "app" / "src" / "main" / "AndroidManifest.xml")
    p.set_defaults(func=cmd_patch_main_activity)

    p = sub.add_parser("merge-overlays")
    p.add_argument("--tauri-conf", type=Path, default=DEFAULT_TAURI_CONF)
    p.add_argument("--android-conf", type=Path, default=DEFAULT_ANDROID_CONF)
    p.add_argument("--config", action="append", default=[])
    p.set_defaults(func=cmd_merge_overlays)

    p = sub.add_parser("relocate-plugins")
    p.add_argument("--gen-dir", type=Path, default=DEFAULT_GEN_DIR)
    p.add_argument("--repo-root", type=Path, default=REPO_ROOT)
    p.add_argument("--app-identifier", required=True)
    p.set_defaults(func=cmd_relocate_plugins)

    p = sub.add_parser("restore-local-plugins")
    p.add_argument("--gen-dir", type=Path, default=DEFAULT_GEN_DIR)
    p.add_argument("--repo-root", type=Path, default=REPO_ROOT)
    p.set_defaults(func=cmd_restore_local_plugins)

    p = sub.add_parser("verify-package")
    p.add_argument("--kind", choices=("apk", "aab"), required=True)
    p.add_argument("--path", type=Path, required=True)
    p.add_argument("--expected-abis", default="")
    p.add_argument("--lib-name", default="brulion_lib")
    p.add_argument("--expect-compressed", action="store_true")
    p.add_argument("--print-abi-tag", action="store_true")
    p.add_argument("--webview-debugging", choices=("forbid", "require"), default="forbid")
    p.set_defaults(func=cmd_verify_package)

    args = parser.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
